//! Arrays, epic 18 (#128), in both modes: what stops a script that uses
//! one, the lines of the warnings, and the limits. Each answer is what
//! `php -n` 8.5.14 gives; the values are in
//! `comparison/same_output/array_values.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FAILURE_EXIT_CODE: i32 = 255;

fn run_nphp_in(working_folder: &Path, argument_items: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_nphp"))
        // No ini file of the machine: the tests set what they read.
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .current_dir(working_folder)
        .args(argument_items)
        .output_within_limit()
        .expect("nphp runs")
}

fn create_test_folder(test_name: &str) -> PathBuf {
    let test_folder =
        std::env::temp_dir().join(format!("nphp-array-{}-{test_name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&test_folder);
    std::fs::create_dir_all(&test_folder).expect("test folder");
    test_folder
}

/// What a run gave: exit code, output, error output.
#[derive(Debug, PartialEq)]
struct RunAnswer {
    exit_code: Option<i32>,
    output_text: String,
    error_text: String,
}

fn describe_output(script_output: Output) -> RunAnswer {
    RunAnswer {
        exit_code: script_output.status.code(),
        output_text: String::from_utf8_lossy(&script_output.stdout).into_owned(),
        error_text: String::from_utf8_lossy(&script_output.stderr).into_owned(),
    }
}

/// Writes the files, runs `main.php` in interpreter mode and, when it
/// compiles, as a compiled program, and checks that both give the same
/// answer; gives it. A script that is refused must be refused by `nphp
/// compile` with the same message, and give no program.
fn run_both_modes(test_name: &str, file_items: &[(&str, &str)]) -> RunAnswer {
    let test_folder = create_test_folder(test_name);
    for (file_name, file_text) in file_items {
        std::fs::write(test_folder.join(file_name), file_text).expect("test file");
    }
    let interpreter_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    let compile_output = run_nphp_in(&test_folder, &["compile", "main.php", "-o", "main"]);
    let program_answer = if compile_output.status.success() {
        describe_output(
            Command::new(test_folder.join("main"))
                .current_dir(&test_folder)
                .output_within_limit()
                .expect("the program runs"),
        )
    } else {
        assert!(!test_folder.join("main").exists(), "{test_name}");
        describe_output(compile_output)
    };
    let _ = std::fs::remove_dir_all(&test_folder);
    let folder_text = test_folder.to_string_lossy().into_owned();
    let (interpreter_answer, program_answer) = (
        hide_test_folder(interpreter_answer, &folder_text),
        hide_test_folder(program_answer, &folder_text),
    );
    assert_eq!(program_answer, interpreter_answer, "{test_name}");
    program_answer
}

/// The test's folder, in a run's output, as `ROOT`: PHP's messages name
/// files by their full paths.
fn hide_test_folder(run_answer: RunAnswer, folder_text: &str) -> RunAnswer {
    RunAnswer {
        output_text: run_answer.output_text.replace(folder_text, "ROOT"),
        error_text: run_answer.error_text.replace(folder_text, "ROOT"),
        ..run_answer
    }
}

fn check_answer(
    test_name: &str,
    file_items: &[(&str, &str)],
    (exit_code, output_text, error_text): (i32, &str, &str),
) {
    let run_answer = run_both_modes(test_name, file_items);
    assert_eq!(
        run_answer,
        RunAnswer {
            exit_code: Some(exit_code),
            output_text: output_text.to_string(),
            error_text: error_text.to_string(),
        },
        "{test_name}"
    );
}

/// What stops a script that uses an array, one line each: the line, and
/// what PHP prints for it.
const STOPPED_LINES: &[(&str, &str)] = &[
    (
        "$item_list = [1]; echo $item_list[[]];",
        "\nFatal error: Uncaught TypeError: Cannot access offset of type array on array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; echo isset($item_list[[]]);",
        "\nFatal error: Uncaught TypeError: Cannot access offset of type array in isset or empty in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; unset($item_list[[]]);",
        "\nFatal error: Uncaught TypeError: Cannot unset offset of type array on array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 'str'; echo $item_list[[]];",
        "\nFatal error: Uncaught TypeError: Cannot access offset of type array on string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 'str'; unset($item_list[0]);",
        "\nFatal error: Uncaught Error: Cannot unset string offsets in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 'str'; $item_list[] = 'x';",
        "\nFatal error: Uncaught Error: [] operator not supported for strings in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 'str'; $item_list['x'] = 'x';",
        "\nFatal error: Uncaught TypeError: Cannot access offset of type string on string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 'str'; $item_list[0]['x'] = 'x';",
        "\nFatal error: Uncaught Error: Cannot use string offset as an array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 5; $item_list[] = 1;",
        "\nFatal error: Uncaught Error: Cannot use a scalar value as an array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [9223372036854775807 => 1]; $item_list[] = 2;",
        "\nFatal error: Uncaught Error: Cannot add element to the array as the next element is already occupied in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = 5; unset($item_list[1]); echo 'ok';",
        "\nFatal error: Uncaught Error: Cannot unset offset in a non-array variable in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = ['n' => [1]]; $item_list['n']++;",
        "\nFatal error: Uncaught TypeError: Cannot increment array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = ['n' => [1]]; $item_list['n'] += 5;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array + int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = ['n' => 6]; $item_list['n'] %= 0;",
        "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1,2]; echo $item_list[] ?? 5;",
        "\nFatal error: Cannot use [] for reading in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$quiet_value = 'abc'; $quiet_value[1] .= 'z'; echo $quiet_value;",
        "\nFatal error: Uncaught Error: Cannot use assign-op operators with string offsets in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$quiet_value = 'abc'; $quiet_value[1]++; echo $quiet_value;",
        "\nFatal error: Uncaught Error: Cannot increment/decrement string offsets in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$quiet_value = 'abc'; $quiet_value[$item_index] = $inner_index;",
        "\nWarning: Undefined variable $item_index in ROOT/main.php on line 2\n\nWarning: String offset cast occurred in ROOT/main.php on line 2\n\nWarning: Undefined variable $inner_index in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Cannot assign an empty string to a string offset in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo -[];",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 1 - [];",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int - array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; echo ~$item_list;",
        "\nFatal error: Uncaught TypeError: Cannot perform bitwise not on array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; --$item_list;",
        "\nFatal error: Uncaught TypeError: Cannot decrement array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; echo $item_list % 2;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array % int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; echo $item_list << 2;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array << int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count(5);",
        "\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, int given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count(null);",
        "\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, null given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count(true);",
        "\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, true given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count(false);",
        "\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, false given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo sizeof('x');",
        "\nFatal error: Uncaught TypeError: sizeof(): Argument #1 ($value) must be of type Countable|array, string given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count();",
        "\nFatal error: Uncaught ArgumentCountError: count() expects at least 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): count()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count([1], 5);",
        "\nFatal error: Uncaught ValueError: count(): Argument #2 ($mode) must be either COUNT_NORMAL or COUNT_RECURSIVE in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): count(Array, 5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo count([1], []);",
        "\nFatal error: Uncaught TypeError: count(): Argument #2 ($mode) must be of type int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): count(Array, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "const LA = [1,2]; LA[0] = 5;",
        "\nFatal error: Cannot use temporary expression in write context in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$item_list = 5; $item_list += [5];",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int + array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = null; $item_list += [5]; echo $item_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: null + array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo match([1]) { [1] => 'arr', default => 'd' }; echo match([1]) { [2] => 'arr' };",
        "arr\nFatal error: Uncaught UnhandledMatchError: Unhandled match case of type array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1]; echo $item_list, \"\\n\"; exit($item_list);",
        "\nWarning: Array to string conversion in ROOT/main.php on line 2\nArray\n\nFatal error: Uncaught TypeError: exit(): Argument #1 ($status) must be of type string|int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): exit(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$function_name = ['a','b']; $function_name();",
        "\nFatal error: Uncaught Error: Class \"a\" not found in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$function_name = [1]; $function_name();",
        "\nFatal error: Uncaught Error: Array callback must have exactly two elements in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$function_name = ['a','b','c']; call_user_func($function_name);",
        "\nFatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, array callback must have exactly two members in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "call_user_func(['a', 'b'], 1);",
        "\nFatal error: Uncaught TypeError: call_user_func(): Argument #1 ($callback) must be a valid callback, class \"a\" not found in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo function_exists([]);",
        "\nFatal error: Uncaught TypeError: function_exists(): Argument #1 ($function) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): function_exists(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo define([], 1);",
        "\nFatal error: Uncaught TypeError: define(): Argument #1 ($constant_name) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): define(Array, 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo defined([]);",
        "\nFatal error: Uncaught TypeError: defined(): Argument #1 ($constant_name) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): defined(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo constant([]);",
        "\nFatal error: Uncaught TypeError: constant(): Argument #1 ($name) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): constant(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo ini_set('precision', []);",
        "\nFatal error: Uncaught TypeError: ini_set(): Argument #2 ($value) must be of type string|int|float|bool|null in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): ini_set('precision', Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo ini_get([]);",
        "\nFatal error: Uncaught TypeError: ini_get(): Argument #1 ($option) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): ini_get(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo error_reporting([]);",
        "\nFatal error: Uncaught TypeError: error_reporting(): Argument #1 ($error_level) must be of type ?int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): error_reporting(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "trigger_error([]);",
        "\nFatal error: Uncaught TypeError: trigger_error(): Argument #1 ($message) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): trigger_error(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "trigger_error('x', []);",
        "\nFatal error: Uncaught TypeError: trigger_error(): Argument #2 ($error_level) must be of type int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): trigger_error('x', Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "set_error_handler([]);",
        "\nFatal error: Uncaught TypeError: set_error_handler(): Argument #1 ($callback) must be a valid callback or null, array callback must have exactly two members in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): set_error_handler(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "set_error_handler(['a', 'b']);",
        "\nFatal error: Uncaught TypeError: set_error_handler(): Argument #1 ($callback) must be a valid callback or null, class \"a\" not found in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): set_error_handler(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo rand([], 1);",
        "\nFatal error: Uncaught TypeError: rand(): Argument #1 ($min) must be of type int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): rand(Array, 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo rand(1, []);",
        "\nFatal error: Uncaught TypeError: rand(): Argument #2 ($max) must be of type int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): rand(1, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "error_log([]);",
        "\nFatal error: Uncaught TypeError: error_log(): Argument #1 ($message) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): error_log(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "set_time_limit([]);",
        "\nFatal error: Uncaught TypeError: set_time_limit(): Argument #1 ($seconds) must be of type int, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): set_time_limit(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$item_list = [1, , 2];",
        "\nFatal error: Cannot use empty array elements in arrays in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "if (false) { $item_list = [[] => 1]; } echo 1;",
        "\nFatal error: Illegal offset type in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$other_list=[1]; echo '' * $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$other_list=[1]; echo 1.5 * $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * float in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$other_list=[1]; echo 1 | $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array | int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$other_list=[1]; echo 1 & $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array & int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$other_list=[1]; echo null ^ $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array ^ null in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a) { $m = 'abc'; return $m * $a; } $x = [2]; echo f($x);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: string * array in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a) { $m = [2]; return $m & $a; } $x = 'abc'; echo f($x);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array & string in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f('abc')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a) { return ($a + 1) | $a; } function g($a, $b) { return $a ^ $b; } echo g(1, [3]);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int ^ array in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): g(1, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a, $b) { return $a * $b; } $x = [2]; echo f(4, $x);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f(4, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a, $b) { return ($a . '') * $b; } echo f(4, [2]);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * string in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f(4, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a, $b) { return $b * ($a . ''); } echo f(4, [2]);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * string in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f(4, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f($a) { return 3 | $a; } echo f([4]);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array | int in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function g() { return [1]; } $y = 1; echo ($y + 1) * g();",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function g() { return [1]; } $y = 1; echo g() * ($y + 1);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function g() { return [1]; } $y = 1; echo $y * g();",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function g() { return [1]; } $y = 1; echo eval('return ($y + 1) & g();');",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array & int in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(2): eval()\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
    ),
    (
        "function g() { return [1]; } $y = [1]; echo count($y) * g();",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function g() { return [1]; } echo rand(1, 1) * g();",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$y = 1; echo ($z = 1) * [$y];",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 5 * ($z = [1]);",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "const L = [1]; const M = 2 * L; echo M;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "const L = [1]; function f($a = 2 | L) { return $a; } echo f();",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int | array in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "const L = [1]; echo 2 * L;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 'xy' & (2 & 1.5);",
        "\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: Unsupported operand types: int & string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$some_value = 'xy' | (3 * [1.5][0] & 1.5);",
        "\nDeprecated: Implicit conversion from float 4.5 to int loses precision in ROOT/main.php on line 2\n\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: Unsupported operand types: int | string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function f() { return ('xy' ^ (2 | 1.5)) . ''; } echo f();",
        "\nDeprecated: Implicit conversion from float 1.5 to int loses precision in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: Unsupported operand types: int ^ string in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): f()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$other_list=[1]; echo 1 ** $other_list;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int ** array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 1 * [2];",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$first_value=\"b\"; echo \"5a\" * $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: string * string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 1.5 * [1] * 2;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: float * array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$first_value=[1]; echo true & $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array & bool in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$first_value=[1]; echo 5 % $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int % array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$first_value=[1]; echo 5 << $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: int << array in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$second_value=1; $first_value=[1]; echo ($second_value+1) ^ $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array ^ int in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$second_value=1; $first_value=[1]; echo ($second_value == 1) * $first_value;",
        "\nFatal error: Uncaught TypeError: Unsupported operand types: array * bool in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$second_value=1; $first_value=[1]; $key_value='y'; echo $$key_value * $first_value;",
        "\nWarning: Undefined variable $y in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: Unsupported operand types: array * null in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 'a'; $number_value = 5; next($number_value);",
        "a\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 'a'; next([1]);",
        "a\nFatal error: Uncaught Error: next(): Argument #1 ($array) could not be passed by reference in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo end($made_list = [1, 2]);",
        "\nFatal error: Uncaught Error: end(): Argument #1 ($array) could not be passed by reference in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo 'a'; function find_number() { return 5; } echo end(find_number());",
        "a\nNotice: Only variables should be passed by reference in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: end(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): end(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo next($missing_list);",
        "\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, null given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(NULL)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "next();",
        "\nFatal error: Uncaught ArgumentCountError: next() expects exactly 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$number_list = [1]; next($number_list, 2);",
        "\nFatal error: Uncaught ArgumentCountError: next() expects exactly 1 argument, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(Array, 2)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo current($missing_list);",
        "\nWarning: Undefined variable $missing_list in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: current(): Argument #1 ($array) must be of type array, null given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): current(NULL)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo call_user_func('next', [1, 2]), call_user_func('end', 5);",
        "\nWarning: next(): Argument #1 ($array) must be passed by reference, value given in ROOT/main.php on line 2\n2\nWarning: end(): Argument #1 ($array) must be passed by reference, value given in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: end(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): end(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$number_items = ['x' => 5]; next($number_items['x']);",
        "\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$number_items = ['x' => 5]; next($number_items['y']['z']);",
        "\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, null given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(NULL)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$text_value = 'abc'; next($text_value[0]);",
        "\nFatal error: Uncaught Error: Cannot create references to/from string offsets in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$text_value = 'abc'; next($text_value['x']);",
        "\nFatal error: Uncaught TypeError: Cannot access offset of type string on string in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$number_list = [1, 2]; echo next($number_list[0.5]);",
        "\nDeprecated: Implicit conversion from float 0.5 to int loses precision in ROOT/main.php on line 2\n\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$text_value = 'x'; $value_name = 'text_value'; next($$value_name);",
        "\nFatal error: Uncaught TypeError: next(): Argument #1 ($array) must be of type array, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): next('x')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function move_on($given_value) { prev($given_value); } move_on('x');",
        "\nFatal error: Uncaught TypeError: prev(): Argument #1 ($array) must be of type array, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): prev('x')\n#1 ROOT/main.php(2): move_on('x')\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "const NUMBER_LIST = [1, 2]; echo reset(NUMBER_LIST);",
        "\nFatal error: Uncaught Error: reset(): Argument #1 ($array) could not be passed by reference in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "eval('$number_value = true; key($number_value);');",
        "\nFatal error: Uncaught TypeError: key(): Argument #1 ($array) must be of type array, true given in ROOT/main.php(2) : eval()'d code:1\nStack trace:\n#0 ROOT/main.php(2) : eval()'d code(1): key(true)\n#1 ROOT/main.php(2): eval()\n#2 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 1\n",
    ),
    (
        "echo 'a'; count(true);",
        "a\nFatal error: Uncaught TypeError: count(): Argument #1 ($value) must be of type Countable|array, true given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$pair_items = [...5];",
        "\nFatal error: Only arrays and Traversables can be unpacked, int given in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$given_text = 'ab'; $pair_items = [1, ...$given_text];",
        "\nFatal error: Uncaught Error: Only arrays and Traversables can be unpacked, string given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function take_items($first_item) {} take_items(...null);",
        "\nFatal error: Uncaught TypeError: Only arrays and Traversables can be unpacked, null given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function take_items($first_item, $second_item) {} take_items(...[1]);",
        "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function take_items(), 1 passed in ROOT/main.php on line 2 and exactly 2 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): take_items(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function take_items($first_item, $second_item) {} call_user_func_array('take_items', [1]);",
        "\nFatal error: Uncaught ArgumentCountError: Too few arguments to function take_items(), 1 passed in ROOT/main.php on line 2 and exactly 2 expected in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): take_items(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function take_items($first_item) { trigger_error('x', $first_item); } take_items(...[5]);",
        "\nFatal error: Uncaught ValueError: trigger_error(): Argument #2 ($error_level) must be one of E_USER_ERROR, E_USER_WARNING, E_USER_NOTICE, or E_USER_DEPRECATED in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): trigger_error('x', 5)\n#1 ROOT/main.php(2): take_items(5)\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "call_user_func_array('no_function', [1, 2]);",
        "\nFatal error: Uncaught TypeError: call_user_func_array(): Argument #1 ($callback) must be a valid callback, function \"no_function\" not found or invalid function name in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "call_user_func_array('rand', 5);",
        "\nFatal error: Uncaught TypeError: call_user_func_array(): Argument #2 ($args) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "echo func_get_args();",
        "\nFatal error: Uncaught Error: func_get_args() cannot be called from the global scope in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): func_get_args()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "function take_items(...$rest_items, $last_item) {}",
        "\nFatal error: Only the last parameter can be variadic in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "function take_items(...$rest_items = []) {}",
        "\nFatal error: Variadic parameter cannot have a default value in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "function take_items(...$rest_items = [], $last_item): ?mixed {}",
        "\nFatal error: Type mixed cannot be marked as nullable since mixed already includes null in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "function take_items(int $first_item, ...$rest_items) {} $found_name = 'call_user_func_array'; $found_name('take_items', ['x', 9]);",
        "\nFatal error: Uncaught TypeError: take_items(): Argument #1 ($first_item) must be of type int, string given in ROOT/main.php:2\nStack trace:\n#0 [internal function]: take_items('x', 9)\n#1 ROOT/main.php(2): call_user_func_array('take_items', Array)\n#2 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "[] = [1];",
        "\nFatal error: Cannot use empty list in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "[$first_item, 'last' => $last_item] = [1, 'last' => 2];",
        "\nFatal error: Cannot mix keyed and unkeyed array entries in assignments in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "[$first_item, ...$rest_items] = [1, 2];",
        "\nFatal error: Spread operator is not supported in assignments in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "list(1) = [1];",
        "\nFatal error: Assignments can only happen to writable values in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "[$first_item, [$second_item]] = [1, 2]; echo rand(...[1]);",
        "\nWarning: Cannot use int as array in ROOT/main.php on line 2\n\nFatal error: Uncaught ArgumentCountError: rand() expects exactly 2 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): rand(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$no_name = 'no_function'; $no_name(...[1, [2]]);",
        "\nFatal error: Uncaught Error: Call to undefined function no_function() in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$GLOBALS = [];",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "function change_globals() { $GLOBALS += [1]; }",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$GLOBALS++;",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "unset($GLOBALS);",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "foreach ([1] as $GLOBALS) {}",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "[$GLOBALS] = [1];",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$GLOBALS[] = 1;",
        "\nFatal error: Cannot append to $GLOBALS in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "$first_value = $GLOBALS[];",
        "\nFatal error: Cannot append to $GLOBALS in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "isset($first_value, $GLOBALS[]);",
        "\nFatal error: Cannot use [] for reading in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "echo empty($GLOBALS[]);",
        "\nFatal error: Cannot use [] for reading in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "unset($GLOBALS[]);",
        "\nFatal error: Cannot use [] for unsetting in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "isset($GLOBALS[]['name']);",
        "\nFatal error: Cannot append to $GLOBALS in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "function take_globals($GLOBALS) {}",
        "\nFatal error: Cannot re-assign auto-global variable GLOBALS in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "const FIRST_CONSTANT = $GLOBALS['a'];",
        "\nFatal error: Constant expression contains invalid operations in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
    ),
    (
        "next($GLOBALS);",
        "\nFatal error: Uncaught Error: next(): Argument #1 ($array) could not be passed by reference in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$GLOBALS['this'] = 1;",
        "\nFatal error: Uncaught Error: Cannot re-assign $this in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$global_name = 'this'; $GLOBALS[$global_name] = 1;",
        "\nFatal error: Uncaught Error: Cannot re-assign $this in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "$GLOBALS['no_function']();",
        "\nWarning: Undefined global variable $no_function in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Value of type null is not callable in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "eval('$GLOBALS = 1;');",
        "\nFatal error: $GLOBALS can only be modified using the $GLOBALS[$name] = $value syntax in ROOT/main.php(2) : eval()'d code on line 1\nStack trace:\n#0 {main}\n",
    ),
    (
        "compact();",
        "\nFatal error: Uncaught ArgumentCountError: compact() expects at least 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): compact()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract();",
        "\nFatal error: Uncaught ArgumentCountError: extract() expects at least 1 argument, 0 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract([], 0, '', 1);",
        "\nFatal error: Uncaught ArgumentCountError: extract() expects at most 3 arguments, 4 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 0, '', 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], 9);",
        "\nFatal error: Uncaught ValueError: extract(): Argument #2 ($flags) must be a valid extract type in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 9)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], -1);",
        "\nFatal error: Uncaught ValueError: extract(): Argument #2 ($flags) must be a valid extract type in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, -1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], EXTR_PREFIX_SAME);",
        "\nFatal error: Uncaught ValueError: extract(): Argument #3 ($prefix) is required when using this extract type in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 2)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], EXTR_PREFIX_ALL, '1');",
        "\nFatal error: Uncaught ValueError: extract(): Argument #3 ($prefix) must be a valid identifier in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 3, '1')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract('text');",
        "\nFatal error: Uncaught TypeError: extract(): Argument #1 ($array) must be of type array, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract('text')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract('text', 'none');",
        "\nFatal error: Uncaught TypeError: extract(): Argument #1 ($array) must be of type array, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract('text', 'none')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], 'none');",
        "\nFatal error: Uncaught TypeError: extract(): Argument #2 ($flags) must be of type int, string given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 'none')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['a' => 1], EXTR_PREFIX_ALL, []);",
        "\nFatal error: Uncaught TypeError: extract(): Argument #3 ($prefix) must be of type string, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array, 3, Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "extract(['this' => 1]);",
        "\nFatal error: Uncaught Error: Cannot re-assign $this in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "call_user_func('extract', 5);",
        "\nFatal error: Uncaught TypeError: extract(): Argument #1 ($array) must be of type array, int given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): extract(5)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_defined_vars(1);",
        "\nFatal error: Uncaught ArgumentCountError: get_defined_vars() expects exactly 0 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_vars(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "call_user_func('get_defined_vars', 1);",
        "\nFatal error: Uncaught ArgumentCountError: get_defined_vars() expects exactly 0 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_vars(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_included_files(1);",
        "\nFatal error: Uncaught ArgumentCountError: get_included_files() expects exactly 0 arguments, 1 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_included_files(1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_required_files(1, 2);",
        "\nFatal error: Uncaught ArgumentCountError: get_required_files() expects exactly 0 arguments, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_required_files(1, 2)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_defined_functions([]);",
        "\nFatal error: Uncaught TypeError: get_defined_functions(): Argument #1 ($exclude_disabled) must be of type bool, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_functions(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_defined_functions(false, 1);",
        "\nFatal error: Uncaught ArgumentCountError: get_defined_functions() expects at most 1 argument, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_functions(false, 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_defined_constants([]);",
        "\nFatal error: Uncaught TypeError: get_defined_constants(): Argument #1 ($categorize) must be of type bool, array given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_constants(Array)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
    (
        "get_defined_constants(true, 1);",
        "\nFatal error: Uncaught ArgumentCountError: get_defined_constants() expects at most 1 argument, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): get_defined_constants(true, 1)\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
    ),
];

#[test]
fn stop_like_php_with_arrays() {
    for (line_index, (script_line, expected_output)) in STOPPED_LINES.iter().enumerate() {
        check_answer(
            &format!("stop-{line_index}"),
            &[("main.php", &format!("<?php\n{script_line}\n"))],
            (FAILURE_EXIT_CODE, expected_output, ""),
        );
    }
}

/// Each warning at the line of the value it is about, and an element read
/// and written in code from `eval` and in an included file.
#[test]
fn give_messages_at_their_lines() {
    check_answer(
        "lines",
        &[
            (
                "main.php",
                "<?php\n$name_items = ['first' => 1];\necho $name_items['none']\n  . $name_items[7];\neval('$name_items[] = 5; echo $name_items[9];');\ninclude 'part.php';\necho $name_items;\necho count($name_items), \"\\n\";\n",
            ),
            (
                "part.php",
                "<?php\n\n$name_items['part'] = 'p';\necho $name_items[0], $name_items['gone'];\n",
            ),
        ],
        (
            0,
            "\nWarning: Undefined array key \"none\" in ROOT/main.php on line 3\n\nWarning: Undefined array key 7 in ROOT/main.php on line 4\n\nWarning: Undefined array key 9 in ROOT/main.php(5) : eval()'d code on line 1\n5\nWarning: Undefined array key \"gone\" in ROOT/part.php on line 4\n\nWarning: Array to string conversion in ROOT/main.php on line 7\nArray3\n",
            "",
        ),
    );
}

/// An array counts against `memory_limit`, whose message is PHP's but for
/// the sizes.
#[test]
fn stop_at_the_memory_limit() {
    let run_answer = run_both_modes(
        "memory",
        &[(
            "main.php",
            "<?php\nini_set('memory_limit', '8M');\n$number_list = [];\nwhile (true) {\n    $number_list[] = 1;\n}\n",
        )],
    );
    assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert!(
        run_answer.output_text.starts_with(
            "\nFatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate "
        ),
        "{run_answer:?}"
    );
}

/// A table of string keys that grows key by key counts against
/// `memory_limit` too, through every size of block its rows and its
/// keys take on the way to tens of thousands of keys (improvement 18.3).
#[test]
fn stop_a_table_at_the_memory_limit() {
    let run_answer = run_both_modes(
        "memory-table",
        &[(
            "main.php",
            "<?php\nini_set('memory_limit', '8M');\n$label_items = [];\n$key_number = 0;\nwhile (true) {\n    $label_items['key ' . $key_number] = 'label ' . $key_number;\n    $key_number++;\n}\n",
        )],
    );
    assert_eq!(run_answer.exit_code, Some(FAILURE_EXIT_CODE));
    assert!(
        run_answer.output_text.starts_with(
            "\nFatal error: Allowed memory size of 8388608 bytes exhausted (tried to allocate "
        ),
        "{run_answer:?}"
    );
}

/// Arrays a million deep are let go of without running out of stack.
#[test]
fn let_go_of_deep_arrays() {
    check_answer(
        "deep",
        &[(
            "main.php",
            "<?php\n$deep_list = [];\nfor ($step_index = 0; $step_index < 1000000; $step_index++) {\n    $deep_list = [$deep_list];\n}\necho count($deep_list), \"\\n\";\n$deep_list = null;\necho \"gone\\n\";\n",
        )],
        (0, "1\ngone\n", ""),
    );
}

/// No copy is made of an array before one of two changes: with a list of a
/// million numbers, which takes 16 MB, the limit leaves no room for one,
/// wherever the list was before it is written to.
#[test]
fn share_arrays_until_a_write() {
    let list_text = "<?php\nini_set('memory_limit', '30M');\nfunction read_first($given_list) { return $given_list[0]; }\nfunction give_back($given_list) { return $given_list; }\n$big_list = [];\nfor ($item_index = 0; $item_index < 1000000; $item_index++) { $big_list[] = $item_index; }\n$list_name = 'big_list';\n";
    let write_items = [
        "echo read_first($big_list);\n$big_list[1] = 'x';",
        "$other_list = give_back($big_list);\n$other_list = null;\n$big_list[1] = 'x';",
        "if ($big_list && $big_list != 5 && isset($big_list[3])) { $big_list[1] = 'x'; }",
        "echo call_user_func('read_first', $big_list);\n$big_list[1] = 'x';",
        "$$list_name[1] = 'x';",
        "$$list_name[0]++;\n$$list_name[1] .= 'y';\n$big_list[1] = 'x';",
        "eval('$big_list[1] = \"x\";');",
        "eval('$$list_name[1] = \"x\";');",
        "$outer_list = [$big_list];\n$big_list = null;\n$outer_list[0][1] = 'x';\n$big_list = $outer_list[0];",
    ];
    for write_text in write_items {
        let script_text = format!(
            "{list_text}{write_text}\necho ' ', count($big_list), $big_list[1], \"\\n\";\n"
        );
        let run_answer = run_both_modes("shared", &[("main.php", &script_text)]);
        assert!(
            run_answer.output_text.ends_with(" 1000000x\n")
                && !run_answer.output_text.contains("Fatal"),
            "{write_text}: {run_answer:?}"
        );
    }
    // One that is needed is made, and counts against the limit.
    let script_text = format!("{list_text}$other_list = $big_list;\n$big_list[1] = 'x';\n");
    let run_answer = run_both_modes("shared", &[("main.php", &script_text)]);
    assert!(
        run_answer
            .output_text
            .contains("Allowed memory size of 31457280 bytes exhausted"),
        "{run_answer:?}"
    );
}

/// What a write by name or code from `eval` took out of a variable is in
/// it again when the script stops: the stack trace shows it.
#[test]
fn give_back_taken_arrays() {
    check_answer(
        "taken",
        &[(
            "main.php",
            "<?php\nfunction change_items($given_items, $given_text) {\n    $item_name = 'given_text';\n    eval('$given_items[] = 1;');\n    $$item_name[0][1] = 2;\n}\nchange_items([1], 'abc');\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot use string offset as an array in ROOT/main.php:5\nStack trace:\n#0 ROOT/main.php(7): change_items(Array, 'abc')\n#1 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
}

/// A short function that changes its parameter and gives it back has its
/// body copied where it is called, and its changed copy written over the
/// array the caller's variable holds: a write that fails there, after
/// turns that went well, still stops at the function's line, with its
/// call and its values in the stack trace.
#[test]
fn stop_in_a_copied_body() {
    check_answer(
        "copied",
        &[(
            "main.php",
            "<?php\nfunction change_copy($given_list, $place_key, $new_value) {\n    $given_list[$place_key] = $new_value;\n    return $given_list;\n}\nfunction run_turns($kept_list, $turn_count) {\n    $changed_list = [];\n    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {\n        $changed_list = change_copy($kept_list, $turn_index, $turn_index * 2);\n        echo count($changed_list), $changed_list[$turn_index], \"\\n\";\n        if ($turn_index == 2) {\n            $kept_list = 7;\n        }\n    }\n}\nrun_turns([5, 6, 7], 5);\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "30\n32\n34\n\nFatal error: Uncaught Error: Cannot use a scalar value as an array in ROOT/main.php:3\nStack trace:\n#0 ROOT/main.php(9): change_copy(7, 3, 6)\n#1 ROOT/main.php(16): run_turns(7, 5)\n#2 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

/// A list of a million whole numbers takes 16 MB: PHP 8.5 needs a limit of
/// 28 MB to make it.
#[test]
fn hold_a_million_numbers() {
    check_answer(
        "million",
        &[(
            "main.php",
            "<?php\nini_set('memory_limit', '18M');\n$number_list = [];\nfor ($item_index = 0; $item_index < 1000000; $item_index++) {\n    $number_list[] = $item_index;\n}\necho count($number_list), $number_list[999999], \"\\n\";\n",
        )],
        (0, "1000000999999\n", ""),
    );
}

/// The bytes an element of a million takes, in memory of the process, in
/// both modes: the numbers of `dev-docs/06-memory-design.md`, and what
/// their blocks grew from (half a byte each in a compiled program).
#[test]
fn take_the_bytes_the_design_says() {
    for (element_name, element_text, most_bytes) in [
        ("numbers", "$item_list[] = $item_index;", 17.4),
        (
            "texts",
            "$item_list[] = 'v' . (100000000 + $item_index);",
            57.4,
        ),
        (
            "keys",
            "$item_list['v' . (100000000 + $item_index)] = $item_index;",
            78.7,
        ),
        ("arrays", "$item_list[] = [$item_index, 1, 2];", 97.4),
    ] {
        let test_folder = create_test_folder(&format!("bytes-{element_name}"));
        for (file_name, element_count) in [("none", 0), ("many", 1_000_000)] {
            std::fs::write(
                test_folder.join(format!("{file_name}.php")),
                format!(
                    "<?php\nini_set('memory_limit', '-1');\n$item_list = [];\nfor ($item_index = 0; $item_index < {element_count}; $item_index++) {{\n    {element_text}\n}}\nerror_log('ready');\nwhile (count($item_list) >= 0) {{\n}}\n"
                ),
            )
            .expect("the script is written");
            let compile_output = run_nphp_in(
                &test_folder,
                &["compile", &format!("{file_name}.php"), "-o", file_name],
            );
            assert!(compile_output.status.success(), "{compile_output:?}");
        }
        let nphp_path = Path::new(env!("CARGO_BIN_EXE_nphp"));
        for (mode_name, held_bytes) in [
            (
                "interpreter",
                read_held_bytes(nphp_path, &["many.php"], &test_folder)
                    - read_held_bytes(nphp_path, &["none.php"], &test_folder),
            ),
            (
                "compiler",
                read_held_bytes(&test_folder.join("many"), &[], &test_folder)
                    - read_held_bytes(&test_folder.join("none"), &[], &test_folder),
            ),
        ] {
            let element_bytes = held_bytes as f64 / 1e6;
            println!("{element_name}, {mode_name} mode: {element_bytes:.1} bytes");
            assert!(
                element_bytes <= most_bytes,
                "{element_name}, {mode_name} mode: {element_bytes} bytes, more than {most_bytes}"
            );
        }
        let _ = std::fs::remove_dir_all(&test_folder);
    }
}

/// The memory a program has taken for itself when it writes its first line
/// on the error output; it is stopped then. The pages of the program's own
/// file are left out: Linux maps more or fewer of them around the code that
/// runs, up to 1.3 MB apart in a test build, however large the array is.
fn read_held_bytes(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> i64 {
    let mut running_program = Command::new(program_path)
        .args(argument_items)
        .env_remove("PHPRC")
        .env_remove("PHP_INI_SCAN_DIR")
        .current_dir(working_folder)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut error_line = String::new();
    let error_output = running_program.stderr.take().expect("the error output");
    std::io::BufRead::read_line(&mut std::io::BufReader::new(error_output), &mut error_line)
        .expect("a line");
    let status_text = std::fs::read_to_string(format!("/proc/{}/status", running_program.id()))
        .expect("the program runs");
    let _ = running_program.kill();
    let _ = running_program.wait();
    assert!(error_line.contains("ready"), "{error_line}");
    status_text
        .lines()
        .find_map(|status_line| status_line.strip_prefix("RssAnon:"))
        .and_then(|size_text| size_text.trim().trim_end_matches(" kB").parse::<i64>().ok())
        .expect("RssAnon")
        * 1024
}

/// A `foreach` over what is no array warns at its line and takes no turn,
/// in the script, in code from `eval` and in an included file.
#[test]
fn walk_like_php_with_warnings() {
    check_answer(
        "walk",
        &[
            (
                "main.php",
                "<?php\n$name_items = ['a' => 1, 'b' => 2];\nforeach ($name_items['none']\n  as $item_value) { echo 'no turn'; }\nforeach (\n  5 as $item_key => $item_value) { echo 'no turn'; }\nforeach ([1, 2] as $item_value) {\n  echo $item_value, $missing_value;\n}\neval('foreach (\"text\" as $item_value) { echo 1; } foreach ($name_items as $item_key => $item_value) { echo $item_key; }');\ninclude 'part.php';\necho $item_key, \"\\n\";\n",
            ),
            (
                "part.php",
                "<?php\n\nforeach ($missing_list as $item_value) { }\nforeach ($name_items as $item_key => $name_items) { echo $item_key, $name_items; }\necho end(give_list());\nfunction give_list() { return [1, 2]; }\n",
            ),
        ],
        (
            0,
            "\nWarning: Undefined array key \"none\" in ROOT/main.php on line 3\n\nWarning: foreach() argument must be of type array|object, null given in ROOT/main.php on line 3\n\nWarning: foreach() argument must be of type array|object, int given in ROOT/main.php on line 6\n1\nWarning: Undefined variable $missing_value in ROOT/main.php on line 8\n2\nWarning: Undefined variable $missing_value in ROOT/main.php on line 8\n\nWarning: foreach() argument must be of type array|object, string given in ROOT/main.php(10) : eval()'d code on line 1\nab\nWarning: Undefined variable $missing_list in ROOT/part.php on line 3\n\nWarning: foreach() argument must be of type array|object, null given in ROOT/part.php on line 3\na1b2\nNotice: Only variables should be passed by reference in ROOT/part.php on line 5\n2b\n",
            "",
        ),
    );
}

/// An array taken apart with keys it hasn't, or that is no array, warns at
/// each variable's line, also in `foreach`, in code from `eval` and in an
/// included file, where `...` and `func_get_args` work too.
#[test]
fn take_apart_with_warnings() {
    check_answer(
        "apart",
        &[
            (
                "main.php",
                "<?php\n[$first_item, $second_item] = [1];\n['name' => $first_item,\n 'none' => $second_item] = ['name' => 5];\n[$first_item, [$second_item]] = [1, 2];\n[$first_item] = 'text';\n[$first_item, $second_item] = null;\nforeach ([[1, 2], [3], 4] as [$first_item, $second_item]) {\n  echo $first_item, $second_item, \"\\n\";\n}\neval('[$first_item, $second_item] = [7];');\nfunction list_rest($first_item, ...$rest_items) {\n  return count($rest_items) . count(func_get_args());\n}\necho list_rest(...[1, 2],\n  ...[$no_variable, 4]), \"\\n\";\ninclude 'part.php';\necho $first_item, $third_item, \"\\n\";\n",
            ),
            (
                "part.php",
                "<?php\n\n[$first_item, , $third_item] = [...[8], 9];\nfunction show_values() { return implode_items(func_get_args()); }\nfunction implode_items($value_items) {\n  $value_text = '';\n  foreach ($value_items as $value_item) { $value_text .= $value_item . ','; }\n  return $value_text;\n}\necho call_user_func_array('show_values', [1, 2.5, [3]]), \"\\n\";\n",
            ),
        ],
        (
            0,
            "\nWarning: Undefined array key 1 in ROOT/main.php on line 2\n\nWarning: Undefined array key \"none\" in ROOT/main.php on line 4\n\nWarning: Cannot use int as array in ROOT/main.php on line 5\n\nWarning: Cannot use string as array in ROOT/main.php on line 6\n12\n\nWarning: Undefined array key 1 in ROOT/main.php on line 8\n3\n\nWarning: Cannot use int as array in ROOT/main.php on line 8\n\nWarning: Cannot use int as array in ROOT/main.php on line 8\n\n\nWarning: Undefined array key 1 in ROOT/main.php(11) : eval()'d code on line 1\n\nWarning: Undefined variable $no_variable in ROOT/main.php on line 16\n34\n\nWarning: Undefined array key 2 in ROOT/part.php on line 3\n\nWarning: Array to string conversion in ROOT/part.php on line 7\n1,2.5,Array,\n8\n",
            "",
        ),
    );
}

/// What a `foreach` can't be given yet, or never, is refused where it is
/// read, and so is a function that moves an array's pointer by a name in a
/// variable.
#[test]
fn refuse_other_walks() {
    for (line_index, (script_line, expected_error)) in [
        ("foreach ([1] as $this) { }", "Cannot re-assign $this"),
        (
            "foreach ([1] as give_name()) { }",
            "Can't use function return value in write context",
        ),
        (
            "foreach ([1] as &$item_key => $item_value) { }",
            "Key element cannot be a reference",
        ),
        (
            "foreach ([1] as [$item_key] => $item_value) { }",
            "Cannot use list as key element",
        ),
        ("foreach ([1] as 5) { }", "expecting a variable"),
        ("foreach ([1]) { }", "expecting \"as\""),
        (
            "foreach ([1] as $item_value) { break 2; }",
            "Cannot 'break' 2 levels",
        ),
        (
            "goto inner_place; foreach ([1] as $item_value) { inner_place: }",
            "'goto' into loop or switch statement is disallowed",
        ),
        (
            "$function_name = 'next'; $item_list = [1]; $function_name($item_list);",
            "next() called by a name in a variable",
        ),
    ]
    .iter()
    .enumerate()
    {
        let run_answer = run_nphp_once(&format!("refuse-{line_index}"), script_line);
        assert!(
            run_answer.contains(expected_error),
            "{script_line}: {run_answer}"
        );
    }
}

/// PHP's warnings about `$GLOBALS` and `compact`, each at its line: in a
/// function, in code from `eval` and in an included file.
#[test]
fn name_missing_globals() {
    check_answer(
        "globals",
        &[
            (
                "main.php",
                "<?php\nfunction read_globals() {\n  echo $GLOBALS['no_value'],\n    $GLOBALS['no_other']['key'], \"|\\n\";\n  $global_name = 'worked_out';\n  $GLOBALS[$global_name] .= 'made';\n  $GLOBALS['no_number'] += 1;\n  return compact('global_name',\n    'no_name', [1]);\n}\necho count(read_globals()), $worked_out, $no_number, \"\\n\";\neval('\necho $GLOBALS[\"no_eval\"], count(compact(\"no_second\")), \"\\\\n\";');\ninclude 'part.php';\nextract(['a' => 1], null);\n",
            ),
            (
                "part.php",
                "<?php\n\necho $GLOBALS['no_part'],\n  count(compact('no_third')), \"\\n\";\necho count(get_included_files());\nget_defined_functions(true);\n",
            ),
        ],
        (
            0,
            "\nWarning: Undefined global variable $no_value in ROOT/main.php on line 3\n\nWarning: Undefined global variable $no_other in ROOT/main.php on line 4\n\nWarning: Trying to access array offset on null in ROOT/main.php on line 4\n|\n\nWarning: Undefined global variable $worked_out in ROOT/main.php on line 6\n\nWarning: Undefined global variable $no_number in ROOT/main.php on line 7\n\nWarning: compact(): Undefined variable $no_name in ROOT/main.php on line 8\n\nWarning: compact(): Argument #3 must be string or array of strings, int given in ROOT/main.php on line 8\n1made1\n\nWarning: Undefined global variable $no_eval in ROOT/main.php(12) : eval()'d code on line 2\n\nWarning: compact(): Undefined variable $no_second in ROOT/main.php(12) : eval()'d code on line 2\n0\n\nWarning: Undefined global variable $no_part in ROOT/part.php on line 3\n\nWarning: compact(): Undefined variable $no_third in ROOT/part.php on line 4\n0\n2\nDeprecated: get_defined_functions(): The $exclude_disabled parameter has no effect since PHP 8.0 in ROOT/part.php on line 6\n\nDeprecated: extract(): Passing null to parameter #2 ($flags) of type int is deprecated in ROOT/main.php on line 15\n",
            "",
        ),
    );
}

/// What nphp doesn't understand yet is refused with nphp's own words, never
/// run in another way.
#[test]
fn refuse_scope_forms() {
    for (line_index, (script_line, expected_error)) in [
        (
            "$name_list = ['a']; compact(...$name_list);",
            "not supported: \"...\" in a call of compact()",
        ),
        (
            "extract(...[['a' => 1]]);",
            "not supported: \"...\" in a call of extract()",
        ),
        (
            "extract(['a' => 1], EXTR_REFS);",
            "extract() with EXTR_REFS is not supported by nphp yet",
        ),
        (
            "extract(['_GET' => 1]);",
            "the variable $_GET is an array in PHP, which nphp doesn't support yet",
        ),
        (
            "$function_name = 'compact'; call_user_func($function_name, 'a');",
            "compact() called by call_user_func() is not supported by nphp yet",
        ),
    ]
    .iter()
    .enumerate()
    {
        let run_answer = run_nphp_once(&format!("scope-{line_index}"), script_line);
        assert!(
            run_answer.contains(expected_error),
            "{script_line}: {run_answer}"
        );
    }
}

/// What nphp says of a script of one line, in interpreter mode.
fn run_nphp_once(test_name: &str, script_line: &str) -> String {
    let test_folder = create_test_folder(test_name);
    std::fs::write(
        test_folder.join("main.php"),
        format!("<?php\n{script_line}\n"),
    )
    .expect("the script is written");
    let run_answer = describe_output(run_nphp_in(&test_folder, &["main.php"]));
    assert_ne!(run_answer.exit_code, Some(0), "{script_line}");
    format!("{}{}", run_answer.output_text, run_answer.error_text)
}

/// Variables that only ever get whole numbers, and arrays written with
/// them: compiled code leaves out the looks at their types, and must not
/// where one has no value (yet, or since `unset`), where a file included
/// or a call gives it something else, or where a sum became a float.
#[test]
fn keep_variables_of_numbers() {
    check_answer(
        "number-variables",
        &[
            (
                "main.php",
                "<?php\nfunction list_pair($first, $count) { $number = $count % 5; $first_items = [$first, $number, 'k' => 7, $number]; $first = 'text'; unset($number); $second_items = [@$number, $first]; $number = 3; return [$first_items, $second_items, $number]; }\nfor ($i = 0; $i < 2; ++$i) { $rest = $i % 2; if ($i > 0) { unset($rest); } $pair = [$i, @$rest, 9]; echo $pair[1] === null ? 'null ' : 'number ', $pair[0] + $pair[2], ' '; }\n$changed = 5 % 3; include 'part.php'; $kept = [$changed, 1, $changed]; echo $kept[0], $kept[2], \"\\n\";\n$most = PHP_INT_MAX; $most++; $sum_items = [$most, 1, $most]; echo $sum_items[0] === $sum_items[2] ? 'same ' : 'other ', $sum_items[0], ' ';\n[$one, $two, $three] = list_pair('a', 13); echo $one[0], $one[1], $one['k'], $one[2], ' ', $two[0] ?? 'none', $two[1], $three, \"\\n\";\n$turn = 4 % 3; $turn_items = [$turn, $turn, [$turn, 'x' . $turn, $turn], $turn]; $other_items = $turn_items; $turn = 9 % 5; $turn_items[1] = $turn; echo $turn_items[1], $other_items[1], $turn_items[2][1], $other_items[2][2], $other_items[3], \"\\n\";\n",
            ),
            ("part.php", "<?php\n$changed = 'part';\n"),
        ],
        (
            0,
            "number 9 null 10 partpart\nsame 9.2233720368548E+18 a373 nonetext3\n41x111\n",
            "",
        ),
    );
}

/// `+=`, `-=`, `++` and `--` of one element, which are done in its place
/// where it holds a whole number: not in an array something else uses, nor
/// past the largest number, for another type, or with no such element.
#[test]
fn change_elements_in_place() {
    check_answer(
        "changed-elements",
        &[(
            "main.php",
            r#"<?php
function change_items($given_items, $turn_count) {
    $number_key = 70; $text_key = 'text'; $added = 3;
    for ($i = 0; $i < $turn_count; $i++) {
        $given_items[$number_key] += $added; $given_items[70] -= 1; $given_items['name'] += $i;
        $given_items[$text_key] -= $added; $given_items[$number_key]++; --$given_items['name'];
        $given_items[1] += $given_items[1]; $given_items[$i % 2]--;
    }
    return $given_items;
}
$first_items = [5, 6, 70 => 7, 'name' => 8, 'text' => 9];
$second_items = change_items($first_items, 4);
foreach ($first_items as $first_key => $first_value) { echo $first_key, ':', $first_value, ' ', $second_items[$first_key], ' '; }
echo "\n";
$edge_items = ['most' => PHP_INT_MAX, 'least' => PHP_INT_MIN, 3 => 1.5, 4 => '12', 5 => null, 6 => true];
for ($i = 0; $i < 2; $i++) {
    $shared_items = $edge_items;
    $edge_items['most'] += 1; $edge_items['least']--; $edge_items[3] += 2; $edge_items[4] += 2; $edge_items[5]++;
    foreach ($edge_items as $edge_key => $edge_value) { echo $edge_key, '=', $edge_value, ' '; }
    echo $shared_items['most'] === $edge_items['most'] ? 'same' : 'other', "\n";
}
for ($i = 0; $i < 3; $i++) { @$new_items[$i] += 2; @$new_items['k']++; $new_items[] = $i; }
foreach ($new_items as $new_key => $new_value) { echo $new_key, ':', $new_value, ' '; }
echo "\n";
"#,
        )],
        (
            0,
            r#"0:5 3 1:6 91 70:7 19 name:8 10 text:9 -3 
most=9.2233720368548E+18 least=-9.2233720368548E+18 3=3.5 4=14 5=1 6=1 other
most=9.2233720368548E+18 least=-9.2233720368548E+18 3=5.5 4=16 5=2 6=1 same
0:2 k:3 1:2 2:3 3:2 
"#,
            "",
        ),
    );
}

/// Strings read from an array into a variable that holds another string,
/// the key itself or the very array, and short strings made from numbers
/// of every length and both signs.
#[test]
fn read_strings_of_elements() {
    check_answer(
        "read-strings",
        &[(
            "main.php",
            r#"<?php
$name_items = ['short' => 'ab', 'long' => 'a string longer than most of them', 'next' => 'short', 'list' => [1, 2]];
for ($i = 0; $i < 3; $i++) {
    $found = $name_items['short']; $name_items['short'] .= 'c'; echo $found, ' ';
    $found = $name_items['long']; echo $found, ' ';
    $key = 'next'; $key = $name_items[$key]; $key = $name_items[$key]; echo $key, ' ';
    $inner = $name_items; $inner = $inner['list']; $inner = $inner[1]; echo $inner, ' ';
    $inner = $name_items; $inner = $inner['next']; echo $inner, isset($name_items['long']) ? ' set ' : ' unset ';
    echo empty($name_items['short']) ? 'empty' : 'full', ' ', $name_items['none'] ?? 'none', "\n";
}
for ($i = -10001; $i < 100000; $i += 9973) { $key = 'n' . $i; $made[$key] = $i . '|' . -$i; echo $key, $made[$key], ' '; }
echo "\n";
"#,
        )],
        (
            0,
            r#"ab a string longer than most of them abc 2 short set full none
abc a string longer than most of them abcc 2 short set full none
abcc a string longer than most of them abccc 2 short set full none
n-10001-10001|10001 n-28-28|28 n99459945|-9945 n1991819918|-19918 n2989129891|-29891 n3986439864|-39864 n4983749837|-49837 n5981059810|-59810 n6978369783|-69783 n7975679756|-79756 n8972989729|-89729 n9970299702|-99702 
"#,
            "",
        ),
    );
}

/// Keys of every length in an array written with `[...]`, looked for by
/// strings made as the script runs: a compiled program has the strings of
/// the longer ones in its constant data, each where a key that is a
/// string's address can be told from a short key (at an even address).
#[test]
fn find_written_keys() {
    check_answer(
        "written-keys",
        &[(
            "main.php",
            r#"<?php
$written_items = ['a' => 'vv1', 'abc' => 'vvvv3', 'abcdefg' => 'vvv7', 'abcdefgh' => 'vvvv8', 'abcdefghi' => 'vvvvv9', 'abcdefghij' => 'v10', 'abcdefghijk' => 'vv11', 'abcdefghijklm' => 'vvvv13', 'abcdefghijklmno' => 'v15', 'abcdefghijklmnop' => 'vv16', 'abcdefghijklmnopq' => 'vvv17', 'abcdefghijklmnopqrs' => 'vvvvv19', 'abcdefghijklmnopqrstuvwx' => 'vvvvv24', 'abcdefghijklmnopqrstuvwxyz01234' => 'vv31', 'abcdefghijklmnopqrstuvwxyz0123456' => 'vvvv33', 'abcdefghijklmnopqrstuvwxyz0123456789ABCD' => 'v40', 'abcdefghijklmnopqrstuvwxyz0123456789ABCDE' => 'vv41'];
$written_items['one more'] = 'last';
$empty_text = rand(0, 0) ? 'x' : '';
foreach ($written_items as $written_key => $written_value) {
    $joined_key = $empty_text . $written_key;
    echo $written_key, ' ', $written_items[$joined_key] ?? 'none', isset($written_items[$joined_key . 'z']) ? ' set' : ' ', "\n";
}
echo $written_items['abcdefghi'] ?? 'none', ' ', $written_items['abcdefghijklmnopqrstuvwxyz0123456'] ?? 'none', ' ', count($written_items), "\n";
unset($written_items['abcdefghijklmnopq'], $written_items['abcdefgh']);
$written_items['abcdefghijklmnopqrstuvwxyz0123456789ABCDE'] .= '!';
echo $written_items['abcdefghijklmnopq'] ?? 'none', ' ', $written_items['abcdefghijklmnopqrstuvwxyz0123456789ABCDE'], ' ', count($written_items), "\n";
"#,
        )],
        (
            0,
            r#"a vv1 
abc vvvv3 
abcdefg vvv7 
abcdefgh vvvv8 
abcdefghi vvvvv9 
abcdefghij v10 
abcdefghijk vv11 
abcdefghijklm vvvv13 
abcdefghijklmno v15 
abcdefghijklmnop vv16 
abcdefghijklmnopq vvv17 
abcdefghijklmnopqrs vvvvv19 
abcdefghijklmnopqrstuvwx vvvvv24 
abcdefghijklmnopqrstuvwxyz01234 vv31 
abcdefghijklmnopqrstuvwxyz0123456 vvvv33 
abcdefghijklmnopqrstuvwxyz0123456789ABCD v40 
abcdefghijklmnopqrstuvwxyz0123456789ABCDE vv41 
one more last 
vvvvv9 vvvv33 18
none vv41! 16
"#,
            "",
        ),
    );
}

/// The last key a table did not have is kept for the next search: what a
/// script writes, takes out, copies or frees in between is seen, in small
/// tables and large ones.
#[test]
fn find_missed_keys() {
    check_answer(
        "missed-keys",
        &[(
            "main.php",
            r#"<?php
// A search that found nothing is kept: each change below must be seen by the next one.
$name_items = ['first' => 1, 'second' => 2, 'a much longer name' => 3];
$short_key = 'k' . rand(5, 5);
$long_key = 'a much longer key ' . rand(5, 5);
foreach ([$short_key, $long_key] as $asked_key) {
    echo isset($name_items[$asked_key]) ? 'set' : 'none', ' ', $name_items[$asked_key] ?? 'none';
    $name_items[$asked_key] = 'written';
    echo ' ', isset($name_items[$asked_key]) ? 'set' : 'none', ' ', $name_items[$asked_key] ?? 'none';
    unset($name_items[$asked_key]);
    echo ' ', isset($name_items[$asked_key]) ? 'set' : 'none', ' ', $name_items[$asked_key] ?? 'none';
    $name_items[$asked_key] ??= 'again';
    echo ' ', $name_items[$asked_key], ' ', count($name_items), "\n";
    unset($name_items[$asked_key]);
}
// The same key missing in one table and there in another, and in a copy.
$other_items = [$short_key => 'other', 'x' => 1];
echo isset($name_items[$short_key]) ? 'set' : 'none', ' ', $other_items[$short_key] ?? 'none', ' ';
$copied_items = $name_items;
echo $copied_items[$short_key] ?? 'none', ' ';
$copied_items[$short_key] = 'copy';
echo $name_items[$short_key] ?? 'none', ' ', $copied_items[$short_key] ?? 'none', "\n";
// The other keys written between the search and the write.
echo isset($name_items[$long_key]) ? 'set' : 'none';
for ($item_index = 0; $item_index < 40; $item_index++) {
    $name_items['more ' . $item_index] = $item_index;
}
$name_items[$long_key] = 'late';
echo ' ', $name_items[$long_key] ?? 'none', ' ', $name_items['more 39'], ' ', $name_items['more 0'], ' ', count($name_items), "\n";
// Tables freed and made again where the last one was, by turns with the key and without.
$found_total = 0;
for ($turn_index = 0; $turn_index < 2000; $turn_index++) {
    $made_items = ['one' => 1, 'two' => 2];
    if ($turn_index % 2) { $made_items[$short_key] = 1; }
    $found_total += isset($made_items[$short_key]) ? 1 : 0;
    $made_items = null;
}
echo $found_total, "\n";
// Strings that PHP hashes to the same number, and a number written as a string.
$same_items = ['Ez' => 'first', 'y' => 0];
$same_key = 'F' . (rand(1, 1) ? 'Y' : 'z');
echo $same_items[$same_key] ?? 'none', ' ', $same_items['E' . 'z'] ?? 'none', ' ';
$same_items[$same_key] = 'second';
echo $same_items[$same_key], ' ', $same_items['Ez'], ' ';
$digit_key = '1' . rand(2, 2);
echo $same_items[$digit_key] ?? 'none', ' ';
$same_items[12] = 'twelve';
echo $same_items[$digit_key] ?? 'none', ' ', isset($same_items['0' . $digit_key]) ? 'set' : 'none', "\n";
// A large table, random, against a list kept beside it.
$large_items = []; $known_items = []; $wrong_count = 0;
for ($item_index = 0; $item_index < 3000; $item_index++) { $large_items['n' . $item_index] = $item_index; $known_items[] = 1; }
for ($turn_index = 0; $turn_index < 20000; $turn_index++) {
    $item_number = rand(0, 2999);
    $item_key = 'n' . $item_number;
    $wrong_count += isset($large_items[$item_key]) !== ($known_items[$item_number] === 1);
    if (rand(0, 1)) { unset($large_items[$item_key]); $known_items[$item_number] = 0; }
    $wrong_count += ($large_items[$item_key] ?? -1) !== ($known_items[$item_number] ? $item_number : -1);
    if (rand(0, 1)) { $large_items[$item_key] = $item_number; $known_items[$item_number] = 1; }
    $wrong_count += empty($large_items[$item_key]) !== ($known_items[$item_number] === 0 || $item_number === 0);
}
echo $wrong_count, "\n";
"#,
        )],
        (
            0,
            r#"none none set written none none again 4
none none set written none none again 4
none other none none copy
none late 39 0 44
1000
none first second first none twelve none
0
"#,
            "",
        ),
    );
}

/// One `extract` given arrays whose keys change from turn to turn, short
/// and long, written in the script and joined as it runs: each value goes
/// to its own key's variable, whatever the call kept of the array before.
#[test]
fn extract_changing_keys() {
    check_answer(
        "changing-keys",
        &[(
            "main.php",
            r#"<?php
function take_values($row) {
    $id = $ie = $name = $seven77 = $eight888 = $eight889 = '-';
    extract($row);
    return "$id $ie $name $seven77 $eight888 $eight889\n";
}
for ($turn = 0; $turn < 6; $turn++) {
    $last = $turn % 3 === 2 ? 'e' : 'd';
    echo take_values(['i' . $last => $turn, 'name' => 'n' . $turn]);
    echo take_values(['id' => $turn, 'name' => 'w']);
    echo take_values(['name' => $turn, 'ie' => 'x']);
    echo take_values(['seven' . 77 => $turn, 'eight88' . (8 + $turn % 2) => 'long' . $turn]);
}
"#,
        )],
        (
            0,
            "0 - n0 - - -\n0 - w - - -\n- x 0 - - -\n- - - 0 long0 -\n1 - n1 - - -\n1 - w - - -\n- x 1 - - -\n- - - 1 - long1\n- 2 n2 - - -\n2 - w - - -\n- x 2 - - -\n- - - 2 long2 -\n3 - n3 - - -\n3 - w - - -\n- x 3 - - -\n- - - 3 - long3\n4 - n4 - - -\n4 - w - - -\n- x 4 - - -\n- - - 4 long4 -\n- 5 n5 - - -\n5 - w - - -\n- x 5 - - -\n- - - 5 - long5\n",
            "",
        ),
    );
}

/// The strings a `foreach` gives for the keys a table keeps itself are
/// given again on the next row: each is right, whatever keys come in
/// between and whatever the script does with one.
#[test]
fn walk_short_keys() {
    check_answer(
        "walked-keys",
        &[(
            "main.php",
            r#"<?php
// Rows of the same short keys, of more keys than strings are kept for, of
// long, empty and number keys, one loop in another.
$row_items = [];
for ($row_index = 0; $row_index < 4; $row_index++) {
    $row_items[] = ['id' => $row_index, 'age' => 7, 'role' => 'a', '' => 1, 0 => 2, -5 => 3, '08' => 4,
        'longer key' => 5, 'seven77' => 6, 'eight888' => 7, "a\0" => 8];
}
$many_items = [];
for ($key_number = 0; $key_number < 40; $key_number++) { $many_items['k' . $key_number] = $key_number; }
$seen_text = '';
$kept_key = null;
$key_items = [];
foreach ($row_items as $row_key => $row) {
    foreach ($row as $name => $value) {
        $seen_text .= $row_key . '/' . $name . '=' . $value . ($name === 0 || $name === -5 ? 'i' : 's') . ' ';
        if ($name === 'role') { $kept_key = $name; }
        if ($name === 'age') { unset($row['role']); }
        $key_items[] = $name;
        $name .= '!';
        $name = $name . $value;
        $seen_text .= $name . ' ';
        foreach (['id' => 1, 'x' => 2] as $inner_name => $inner_value) { $seen_text .= $inner_name . $inner_value; }
    }
    foreach ($many_items as $name => $value) { if ($name !== 'k' . $value) { echo "wrong $name\n"; } }
    foreach ($row as $value => $value) { $seen_text .= $value . ','; }
}
echo $seen_text, "\n", $kept_key, ' ', count($key_items), "\n";
unset($row['age']);
foreach ($row as $name => $value) { echo $name, ':', $value, ' '; }
foreach ($key_items as $place => $key) { if ($key !== $key_items[$place % 11]) { echo "wrong $place\n"; } }
end($row_items[0]); prev($row_items[0]); echo key($row_items[0]), key($row_items[0]), key($row_items[0]), "\n";
"#,
        )],
        (
            0,
            "0/id=0s id!0 id1x20/age=7s age!7 id1x20/role=as role!a id1x20/=1s !1 id1x20/0=2i 0!2 id1x20/-5=3i -5!3 id1x20/08=4s 08!4 id1x20/longer key=5s longer key!5 id1x20/seven77=6s seven77!6 id1x20/eight888=7s eight888!7 id1x20/a\0=8s a\0!8 id1x2id,age,,0,-5,08,longer key,seven77,eight888,a\0,1/id=1s id!1 id1x21/age=7s age!7 id1x21/role=as role!a id1x21/=1s !1 id1x21/0=2i 0!2 id1x21/-5=3i -5!3 id1x21/08=4s 08!4 id1x21/longer key=5s longer key!5 id1x21/seven77=6s seven77!6 id1x21/eight888=7s eight888!7 id1x21/a\0=8s a\0!8 id1x2id,age,,0,-5,08,longer key,seven77,eight888,a\0,2/id=2s id!2 id1x22/age=7s age!7 id1x22/role=as role!a id1x22/=1s !1 id1x22/0=2i 0!2 id1x22/-5=3i -5!3 id1x22/08=4s 08!4 id1x22/longer key=5s longer key!5 id1x22/seven77=6s seven77!6 id1x22/eight888=7s eight888!7 id1x22/a\0=8s a\0!8 id1x2id,age,,0,-5,08,longer key,seven77,eight888,a\0,3/id=3s id!3 id1x23/age=7s age!7 id1x23/role=as role!a id1x23/=1s !1 id1x23/0=2i 0!2 id1x23/-5=3i -5!3 id1x23/08=4s 08!4 id1x23/longer key=5s longer key!5 id1x23/seven77=6s seven77!6 id1x23/eight888=7s eight888!7 id1x23/a\0=8s a\0!8 id1x2id,age,,0,-5,08,longer key,seven77,eight888,a\0,\nrole 44\nid:3 :1 0:2 -5:3 08:4 longer key:5 seven77:6 eight888:7 a\0:8 eight888eight888eight888\n",
            "",
        ),
    );
}

/// An element compared with a text joined for the comparison alone, which
/// a compiled program compares where it is.
#[test]
fn compare_joined_elements() {
    check_answer(
        "joined-elements",
        &[(
            "main.php",
            r#"<?php
// An element compared with a text joined for the comparison alone.
$number = rand(12, 12);
$large_number = rand(1234567, 1234567);
$name_items = ['name' => 'n' . $number, 'large' => 'n' . $large_number, 3 => 'n12', 'count' => 12, 'none' => null, 'list' => ['n12'], 'in' => ['name' => 'n' . $number]];
$kept_name = $name_items['name'];
$name_list = ['n12', 'n13', 12, true, null, 'n', '12'];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $answer_text = '';
    $answer_text .= ($name_items['name'] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['name'] !== 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['name'] == 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['name'] != 'n' . $number) ? 'y' : 'n';
    $answer_text .= ('n' . $number === $name_items['name']) ? 'y' : 'n';
    $answer_text .= ($name_items['name'] === 'm' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['name'] === 'n1' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['large'] === 'n' . $large_number) ? 'y' : 'n';
    $answer_text .= ($name_items['large'] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items[3] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['count'] == 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['none'] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['list'] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['list'][0] === 'n' . $number) ? 'y' : 'n';
    $answer_text .= ($name_items['in']['name'] === 'n' . $number) ? 'y' : 'n';
    echo $answer_text, ' ';
    $same_total = 0;
    foreach ($name_list as $list_place => $list_value) {
        $same_total += $name_list[$list_place] === 'n' . $number;
        $same_total += 10 * ($name_list[$list_place] == 'n' . $number);
        if ($name_list[$list_place] !== 'n' . $number) { $same_total += 100; }
    }
    echo $same_total, "\n";
}
// Right after the element is written, and with a number that is none.
$written_items = [];
$found_total = 0;
for ($turn_index = 0; $turn_index < 200; $turn_index++) {
    $label_key = 'k' . $turn_index % 7;
    $written_items[$label_key] = 'label ' . $turn_index;
    $found_total += $written_items[$label_key] === 'label ' . $turn_index;
    $found_total += $written_items[$label_key] === 'label ' . ($turn_index + 1);
}
echo $found_total, ' ', count($written_items), ' ', $written_items['k3'], "\n";
$text_number = '1' . rand(2, 2);
$float_number = $number / 8;
echo $name_items['name'] === 'n' . $text_number ? 'same' : 'other', ' ', $name_items['name'] === 'n' . $float_number ? 'same' : 'other', "\n";
// The string is still held by both, and only by them.
$kept_name .= '!';
echo $kept_name, ' ', $name_items['name'], ' ', $name_items['in']['name'], "\n";
echo $name_items['gone'] === 'n' . $number ? 'same' : 'other', "\n";
echo $name_items['name'] === 'n' . $unknown_number ? 'same' : 'other', "\n";
"#,
        )],
        (
            0,
            r#"ynynynnynynnnyy 621
ynynynnynynnnyy 621
ynynynnynynnnyy 621
200 7 label 199
same other
n12! n12 n12

Warning: Undefined array key "gone" in ROOT/main.php on line 50
other

Warning: Undefined variable $unknown_number in ROOT/main.php on line 51
other
"#,
            "",
        ),
    );
}

/// The array's own pointer past the end of a list that is made a table
/// ([`pointer_past_end.php`](../../../comparison/same_output/pointer_past_end.php)
/// has more): it keeps its number, as in PHP, and is at an element again
/// only when there are as many.
#[test]
fn keep_pointer_past_end() {
    check_answer(
        "pointer-past-end",
        &[(
            "main.php",
            r#"<?php
for ($first_key = 1; $first_key <= 9; $first_key++) {
    $key_items = [$first_key => 1];
    next($key_items);
    $key_items[] = true;
    echo key($key_items) ?? 'none', ' ';
}
$grown_items = [3 => 1, 7 => 2];
end($grown_items);
next($grown_items);
echo "\n";
for ($added_count = 0; $added_count < 9; $added_count++) {
    next($grown_items);
    prev($grown_items);
    $grown_items[] = $added_count;
    echo key($grown_items) ?? 'none', ' ';
}
$text_items = [2 => 1];
next($text_items);
$text_items['name'] = 2;
echo "\n", key($text_items) ?? 'none', ' ';
$text_items[] = 3;
$text_items[] = 4;
echo key($text_items), "\n";
"#,
        )],
        (
            0,
            "2 3 4 5 6 7 none 9 10 \nnone none none none none none 14 15 16 \nnone 4\n",
            "",
        ),
    );
}

/// The key `$list[] = ...` takes after the last elements of a list were
/// taken out ([`next_keys.php`](../../../comparison/same_output/next_keys.php)
/// has more): a value written past the end of a list by its key makes it
/// the one after, also when that is lower, and any other array only ever
/// raises it. The copy of an array with no element is a list again.
#[test]
fn take_next_key_after_unset() {
    check_answer(
        "next-key-after-unset",
        &[(
            "main.php",
            r#"<?php
function show_keys($shown_items) {
    $shown_items[] = 'mark';
    foreach ($shown_items as $item_key => $item_value) { echo $item_key, ' '; }
    echo "\n";
}
$written_back = [1, 2, 3];
unset($written_back[2]);
unset($written_back[1]);
$written_back[1] = 5;
show_keys($written_back);
$emptied_list = [1, 2];
unset($emptied_list[0]);
unset($emptied_list[1]);
show_keys($emptied_list);
$emptied_list[0] = 5;
show_keys($emptied_list);
$shorter_list = [1, 2];
unset($shorter_list[1]);
show_keys($shorter_list);
$named_items = [1, 2, 3];
unset($named_items[2], $named_items[1], $named_items[0]);
$named_items['a'] = 5;
show_keys($named_items);
$holed_list = [1, 2, 3, 4, 5, 6];
unset($holed_list[2], $holed_list[5], $holed_list[4], $holed_list[3]);
$holed_list[3] = 7;
show_keys($holed_list);
$table_items = [1, 2, 3, 4];
unset($table_items[1]);
$table_items[1] = 5;
unset($table_items[1], $table_items[3], $table_items[2]);
$table_items[2] = 6;
show_keys($table_items);
$gap_list = [1, 2, 3, 4, 5, 6];
unset($gap_list[5], $gap_list[4], $gap_list[3], $gap_list[2], $gap_list[1]);
$gap_list[3] = 7;
show_keys($gap_list);
$source_list = [1, 2, 3, 4];
unset($source_list[3], $source_list[2]);
$copied_list = $source_list;
$copied_list[2] = 7;
show_keys($copied_list);
show_keys($source_list);
$source_items = ['a' => 1, 4 => 2];
unset($source_items['a'], $source_items[4]);
$copied_items = $source_items;
$copied_items[2] = 1;
show_keys($copied_items);
$source_items[2] = 1;
show_keys($source_items);
"#,
        )],
        (
            0,
            "0 1 2 \n2 \n0 1 \n0 2 \na 3 \n0 1 3 4 \n0 2 4 \n0 3 4 \n0 1 2 3 \n0 1 4 \n2 3 \n2 5 \n",
            "",
        ),
    );
}

/// An array with no element that a value of a statement before held too
/// ([`held_array_uses.php`](../../../comparison/same_output/held_array_uses.php)
/// has more): that value goes when it was used, as in PHP, so the array is
/// written where it is and keeps its next key. One that a variable still
/// holds is copied, and PHP's copy starts from the key written.
#[test]
fn write_array_after_use() {
    check_answer(
        "array-after-use",
        &[(
            "main.php",
            r#"<?php
function give_same($given_items) {
    return $given_items;
}
function show_keys($shown_items) {
    foreach ($shown_items as $item_key => $item_value) {
        echo $item_key, ' ';
    }
    echo "\n";
}
for ($use_index = 0; $use_index < 7; $use_index++) {
    $made_items = [];
    $made_items[100] = 1;
    $made_items[-3] = 1;
    unset($made_items[100], $made_items[-3]);
    if ($use_index == 0 && $made_items !== (array) $made_items) {
        echo "not the same\n";
    }
    if ($use_index == 1) {
        $is_same = (array) $made_items == [1];
    }
    if ($use_index == 2 && ($use_index ? $made_items : 1)) {
        echo "some\n";
    }
    if ($use_index == 3) {
        give_same($made_items);
    }
    if ($use_index == 4 && give_same($made_items) == 1) {
        echo "one\n";
    }
    if ($use_index == 5) {
        $is_same = [$made_items] == 1;
    }
    if ($use_index == 6) {
        $kept_items = $made_items;
    }
    $made_items[0] = 5;
    $made_items[] = 1;
    show_keys($made_items);
}
$walked_items = [1, 2];
next($walked_items);
next($walked_items);
if ((array) $walked_items === [1]) {
    echo "one\n";
}
$walked_items[] = 3;
echo current($walked_items), "\n";
"#,
        )],
        (
            0,
            "0 101 \n0 101 \n0 101 \n0 101 \n0 101 \n0 101 \n0 1 \n3\n",
            "",
        ),
    );
}
