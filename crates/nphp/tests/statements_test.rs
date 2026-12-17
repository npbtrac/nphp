//! The other statements, epic 17 (#127), story 7, in both modes:
//! `do`, `switch`, `match`, `break`, `continue`, `goto`, the forms with
//! `:`, `print`, `<?=`, `exit`, `const`, `declare` and `__FUNCTION__`.
//! Each answer is what `php -n` 8.5.13 gives, except the refusals, which
//! are nphp's own words; more are in `comparison/same_output/statements.php`
//! and `jumps.php`.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        std::env::temp_dir().join(format!("nphp-statement-{}-{test_name}", std::process::id()));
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

/// `do`, every part of `for`, and bodies with no braces.
#[test]
fn run_loops_like_php() {
    check_answer(
        "do",
        &[(
            "main.php",
            "<?php\n$i = 0; do { echo $i; } while (++$i < 3); do echo \"once\\n\"; while (0);\n$i = 9; do { if ($i % 2) { continue; } echo $i; if ($i < 4) break; } while ($i-- > 0);\n",
        )],
        (0, "012once\n8642", ""),
    );
    check_answer(
        "for-parts",
        &[(
            "main.php",
            "<?php\nfor ($i = 0, $j = 9; $i < $j; $i++, $j--) echo $i, $j, \" \";\nfor (;;) { if ($i++ > 7) break; }\nfor ($k = 0; $missing, $k < 2; $k++);\nfor (; $k < 4;) { echo $k++; } echo $i, $j, $k;\n",
        )],
        (0, "09 18 27 36 45 23944", ""),
    );
    check_answer(
        "no-braces",
        &[(
            "main.php",
            "<?php\nif (0) echo 1; elseif (0) echo 2; else if (1) if (0) echo 3; else echo 4; else echo 5;\nwhile ($i ?? 1) $i = 0; { echo $i; { echo \"in\"; } } if (1);\n",
        )],
        (0, "40in", ""),
    );
    check_answer(
        "break-levels",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 4; $i++) { for ($j = 0; $j < 4; $j++) { if ($j == 2) continue 2; if ($i == 2) break 2; echo $i, $j, \" \"; } }\nwhile (1) { while (1) { while (1) { break (3); } } } echo \"out\";\n",
        )],
        (0, "00 01 10 11 out", ""),
    );
    check_answer(
        "unset-on-the-way",
        &[(
            "main.php",
            "<?php\n$q = 1; do { if (1) { unset($q); continue; } $q = 2; } while ($q ?? 0); echo $q;\nfor ($i = 0; $i < 3; $i++) { if ($i == 1) break; $r = 5; } echo $r; while (1) { if (1) break; $t = 1; } echo $t;\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $q in ROOT/main.php on line 2\n5\nWarning: Undefined variable $t in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

/// `switch`: compares with `==`, falls through, and warns as PHP does.
#[test]
fn choose_by_switch_like_php() {
    check_answer(
        "cases",
        &[(
            "main.php",
            "<?php\nfunction name_it($v) { switch ($v) { case 1: return \"one\"; case \"a\": case \"b\": return \"letter\"; default: return \"other\"; case null: return \"none\"; } }\necho name_it(1), name_it(\"1\"), name_it(\"b\"), name_it(0), name_it(null), name_it(2.5), \"\\n\";\nswitch (3) { case 1: echo 1; case 3: echo 3; case 4: echo 4; break; default: echo \"no\"; }\nswitch (9) { default: echo \"d\"; case 2: echo 2; break; case 3: echo 3; } switch (1) { } switch (print \"x\") { case 1: echo \"printed\"; }\n",
        )],
        (0, "oneoneletternonenoneother\n34d2xprinted", ""),
    );
    check_answer(
        "conditions",
        &[(
            "main.php",
            "<?php\n$n = 7; switch (true) { case $n > 9: echo \"big\"; break; case $n > 5: echo \"middle\"; break; default: echo \"small\"; } switch (false) { case $n: echo 1; break; case 0: echo \"zero\"; }\n",
        )],
        (0, "middlezero", ""),
    );
    check_answer(
        "warnings",
        &[(
            "main.php",
            "<?php\nswitch ($u) { case 1: echo 1;\n case \"a\": echo 2; case 5 + 1:\n echo 3; default: echo \"none\"; }\n$x = 3; switch ($x) { case 1; echo 1;\n case\n 3; echo 3; default; echo 4; }\nfor ($i = 0; $i < 3; $i++) { switch ($i) { case 0: continue; case 1: continue 2; } echo $i; }\n",
        )],
        (
            0,
            "\nDeprecated: Case statements followed by a semicolon (;) are deprecated, use a colon (:) instead in ROOT/main.php on line 5\n\nDeprecated: Case statements followed by a semicolon (;) are deprecated, use a colon (:) instead in ROOT/main.php on line 7\n\nDeprecated: Case statements followed by a semicolon (;) are deprecated, use a colon (:) instead in ROOT/main.php on line 7\n\nWarning: \"continue\" targeting switch is equivalent to \"break\". Did you mean to use \"continue 2\"? in ROOT/main.php on line 8\n\nWarning: Undefined variable $u in ROOT/main.php on line 2\n\nWarning: Undefined variable $u in ROOT/main.php on line 3\n\nWarning: Undefined variable $u in ROOT/main.php on line 3\nnone3402",
            "",
        ),
    );
    check_answer(
        "changed-subject",
        &[(
            "main.php",
            "<?php\n$a = 3; switch ($a) { case $a = 5: echo \"first\"; break; case 5: echo \"second\"; } switch ($a++) { case 5: echo $a; }\n",
        )],
        (0, "first6", ""),
    );
}

/// `match`: compares with `===`, and stops when nothing is identical.
#[test]
fn match_values_like_php() {
    check_answer(
        "arms",
        &[(
            "main.php",
            "<?php\nfunction rate($v) { return match ($v) { 1, 2 => \"low\", \"1\" => \"text\", 1.0 => \"float\", null, false => \"nothing\", default, => \"other\", }; }\necho rate(1), rate(2), rate(\"1\"), rate(1.0), rate(null), rate(false), rate(true), rate(\"a long text of more than twenty two bytes\"), \"\\n\";\n$n = 7; echo match (true) { $n > 9 => \"big\", $n > 5 => \"middle\", default => \"small\" }, match (1) { 1 => match (2) { 2 => \"deep\" } }, match ($n++) { $n - 1 => $n };\nmatch (1) { 1 => print \"done\", 2 => print \"never\" };\n",
        )],
        (
            0,
            "lowlowtextfloatnothingnothingotherother\nmiddledeep8done",
            "",
        ),
    );
    // A remainder, which more than one comparison reads.
    check_answer(
        "remainder",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 6; $i++) { echo match ($i % 3) { 0 => \"a\", 1, 2 => \"b\" }; switch ($i % 4) { case 0: echo 0; break; case 1: echo 1; break; case 2: echo 2; } }\n",
        )],
        (0, "a0b1b2ab0b1", ""),
    );
    check_answer(
        "unmatched",
        &[(
            "main.php",
            "<?php\necho 1;\necho match (5) {\n 1 => 2,\n 3, 4 => 5,\n};\n",
        )],
        (
            255,
            "1\nFatal error: Uncaught UnhandledMatchError: Unhandled match case 5 in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "unmatched-kinds",
        &[(
            "main.php",
            "<?php\nfunction take($v) { return match ($v) { 1 => 1 }; }\nset_error_handler(\"take\"); echo take(1); take(\"it's a long text to cut\");\n",
        )],
        (
            255,
            "1\nFatal error: Uncaught UnhandledMatchError: Unhandled match case 'it's a long tex...' in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): take('it's a long tex...')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "unmatched-in-code",
        &[(
            "main.php",
            "<?php\neval(\"echo 1;\\necho match (2.0) { 2 => 3 };\");\n",
        )],
        (
            255,
            "1\nFatal error: Uncaught UnhandledMatchError: Unhandled match case 2.0 in ROOT/main.php(2) : eval()'d code:2\nStack trace:\n#0 ROOT/main.php(2): eval()\n#1 {main}\n  thrown in ROOT/main.php(2) : eval()'d code on line 2\n",
            "",
        ),
    );
    check_answer(
        "unset-subject",
        &[(
            "main.php",
            "<?php\necho match ($u) { 1 => 2, \"b\" => 3, default => 4 };\necho match (\n$u\n) {\n 1 => 2,\n null => 3\n};\necho match ($u) { 1 => 2, 3 => 4 };\n",
        )],
        (
            255,
            "\nWarning: Undefined variable $u in ROOT/main.php on line 2\n4\nWarning: Undefined variable $u in ROOT/main.php on line 6\n\nWarning: Undefined variable $u in ROOT/main.php on line 4\n3\nWarning: Undefined variable $u in ROOT/main.php on line 9\n\nFatal error: Uncaught UnhandledMatchError: Unhandled match case NULL in ROOT/main.php:9\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 9\n",
            "",
        ),
    );
}

/// `goto`, forwards and back, out of loops, in functions.
#[test]
fn jump_like_php() {
    check_answer(
        "jumps",
        &[(
            "main.php",
            "<?php\n$i = 0; again: if ($i < 3) { echo $i++; goto again; }\nwhile (1) { for (;;) { goto out; } } out: echo \"out\"; goto inside; if (0) { inside: echo \"inside\"; }\nfunction count_down($n) { top: if ($n == 0) goto end; echo $n--; goto top; end: return \"end\"; } echo count_down(3); goto TRUE; echo 9; TRUE: end:\n",
        )],
        (0, "012outinside321end", ""),
    );
    check_answer(
        "unset-before",
        &[(
            "main.php",
            "<?php\n$v = 1; goto skip; back: echo $v; goto end; skip: unset($v); goto back; end:\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $v in ROOT/main.php on line 2\n",
            "",
        ),
    );
}

/// `exit` and `die`, with each kind of value.
#[test]
fn end_scripts_like_php() {
    check_answer(
        "plain",
        &[("main.php", "<?php\necho 1; exit; echo 2;\n")],
        (0, "1", ""),
    );
    check_answer(
        "number",
        &[("main.php", "<?php\necho 1; exit(3);\n")],
        (3, "1", ""),
    );
    check_answer(
        "end-text",
        &[("main.php", "<?php\ndie(\"bye\\n\");\n")],
        (0, "bye\n", ""),
    );
    check_answer(
        "low-byte",
        &[("main.php", "<?php\nexit(-2);\n")],
        (254, "", ""),
    );
    check_answer("true", &[("main.php", "<?php\nexit(true);\n")], (1, "", ""));
    check_answer(
        "null",
        &[("main.php", "<?php\nexit(null);\n")],
        (
            0,
            "\nDeprecated: exit(): Passing null to parameter #1 ($status) of type string|int is deprecated in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "float",
        &[("main.php", "<?php\nexit(\n2.5\n);\n")],
        (
            2,
            "\nDeprecated: Implicit conversion from float 2.5 to int loses precision in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "too-big",
        &[("main.php", "<?php\nexit(1e30);\n")],
        (0, "1.0E+30", ""),
    );
    check_answer(
        "nan",
        &[("main.php", "<?php\n$n = NAN; exit($n);\n")],
        (
            0,
            "\nWarning: unexpected NAN value was coerced to string in ROOT/main.php on line 2\nNAN",
            "",
        ),
    );
    check_answer(
        "unset",
        &[("main.php", "<?php\nexit($u);\n")],
        (
            0,
            "\nWarning: Undefined variable $u in ROOT/main.php on line 2\n\nDeprecated: exit(): Passing null to parameter #1 ($status) of type string|int is deprecated in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "two",
        &[("main.php", "<?php\ndie(1, \"b\");\n")],
        (
            255,
            "\nFatal error: Uncaught ArgumentCountError: exit() expects at most 1 argument, 2 given in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(2): exit(1, 'b')\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "in-function",
        &[(
            "main.php",
            "<?php\nfunction stop($v) { echo \"in\"; exit($v); } echo stop(4), 5;\n",
        )],
        (4, "in", ""),
    );
    check_answer(
        "in-code",
        &[("main.php", "<?php\neval(\"exit(5);\"); echo 1;\n")],
        (5, "", ""),
    );
    check_answer(
        "code-text",
        &[(
            "main.php",
            "<?php\neval('function stop() { exit(\"a long text of more than twenty two bytes\"); }'); stop();\n",
        )],
        (0, "a long text of more than twenty two bytes", ""),
    );
    check_answer(
        "in-include",
        &[
            ("main.php", "<?php\necho 1; include \"part.php\"; echo 2;\n"),
            ("part.php", "<?php echo \"part\"; exit(9);\n"),
        ],
        (9, "1part", ""),
    );
    check_answer(
        "by-name",
        &[(
            "main.php",
            "<?php\n$f = \"EXIT\"; echo function_exists(\"exit\") ? 1 : 0, function_exists(\"die\") ? 1 : 0; register_shutdown_function(\"die\", \"end\"); $f(6);\n",
        )],
        (6, "11end", ""),
    );
    check_answer(
        "shutdown",
        &[(
            "main.php",
            "<?php\nfunction add_end($v) { echo $v; exit($v); } register_shutdown_function(\"add_end\", 7); register_shutdown_function(\"add_end\", 8); exit(6);\n",
        )],
        (7, "7", ""),
    );
    check_answer(
        "shutdown-after-error",
        &[(
            "main.php",
            "<?php\nfunction add_end() { echo \"end\"; exit(7); } register_shutdown_function(\"add_end\"); echo 5 % 0;\n",
        )],
        (
            7,
            "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\nend",
            "",
        ),
    );
    check_answer(
        "error-after-exit",
        &[(
            "main.php",
            "<?php\nfunction add_end() { echo \"end\"; missing_call(); } register_shutdown_function(\"add_end\"); exit(3);\n",
        )],
        (
            255,
            "end\nFatal error: Uncaught Error: Call to undefined function missing_call() in ROOT/main.php:2\nStack trace:\n#0 [internal function]: add_end()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "handler",
        &[(
            "main.php",
            "<?php\nfunction handle($l, $m) { echo \"[\", $m, \"]\"; exit(8); } set_error_handler(\"handle\"); exit(null);\n",
        )],
        (
            8,
            "[exit(): Passing null to parameter #1 ($status) of type string|int is deprecated]",
            "",
        ),
    );
    check_answer(
        "in-value",
        &[(
            "main.php",
            "<?php\n$a = 0; $a or exit(\"no \" . print(\"yes \"));\n",
        )],
        (0, "yes no 1", ""),
    );
}

/// `print` and `<?=`.
#[test]
fn print_like_php() {
    check_answer(
        "print-values",
        &[(
            "main.php",
            "<?php\necho print 1; print \"a\" . \"b\"; echo 1 + print 2 + 3; print 0 or print \"or\"; print print 4; if (print \"\") { echo \"gives 1\"; }\nprint\n$u;\n",
        )],
        (
            0,
            "11ab52041gives 1\nWarning: Undefined variable $u in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "tag",
        &[(
            "main.php",
            "<?php\n?>\n<?= 1, \"b\" ?>x\n<?= \"c\" ?>\ny<?= $u;\n",
        )],
        (
            0,
            "1bx\ncy\nWarning: Undefined variable $u in ROOT/main.php on line 5\n",
            "",
        ),
    );
}

/// `const`, `declare(strict_types=1)` and `__FUNCTION__`.
#[test]
fn declare_constants_like_php() {
    check_answer(
        "values",
        &[(
            "main.php",
            "<?php\nconst RATE = 5, TWICE = RATE * 2, NAME = \"r\" . TWICE, ON = RATE > 3 && !false, PART = NAME[1], LINE = __LINE__, SELF = __FUNCTION__;\necho RATE, TWICE, NAME, ON, PART, LINE, \"[\", SELF, \"]\"; function read_rate() { return RATE; } echo read_rate(); const enum = 1; echo enum;\n",
        )],
        (0, "510r10112[]51", ""),
    );
    check_answer(
        "again",
        &[(
            "main.php",
            "<?php\nconst RATE = 5;\nconst OTHER = 1,\n RATE = 6; echo RATE;\n",
        )],
        (
            0,
            "\nWarning: Constant RATE already defined, this will be an error in PHP 9 in ROOT/main.php on line 3\n5",
            "",
        ),
    );
    check_answer(
        "missing",
        &[("main.php", "<?php\nconst\n A\n =\n MISSING;\n")],
        (
            255,
            "\nFatal error: Uncaught Error: Undefined constant \"MISSING\" in ROOT/main.php:5\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 5\n",
            "",
        ),
    );
    check_answer(
        "zero",
        &[("main.php", "<?php\nconst A = 1,\n B =\n 5 % 0;\n")],
        (
            255,
            "\nFatal error: Uncaught DivisionByZeroError: Modulo by zero in ROOT/main.php:2\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "strict",
        &[(
            "main.php",
            "<?php\ndeclare(strict_types=1); declare(STRICT_TYPES=0); function Give_Name() { return __FUNCTION__; } echo give_name(), __function__, eval(\"declare(strict_types=1); return 3;\");\n",
        )],
        (0, "Give_Name3", ""),
    );
}

/// The forms with `:`, and PHP between text.
#[test]
fn use_colon_forms_like_php() {
    check_answer(
        "forms",
        &[(
            "main.php",
            "<?php\nif (0): echo 1; elseif (1): echo 2; if (0): else: echo \"else\"; endif; else: echo 3; endif;\n$i = 0; while ($i < 2): echo $i++; endwhile; for (; $i < 4; $i++): echo $i; endfor; switch ($i): case 4: echo \"four\"; endswitch;\n",
        )],
        (0, "2else0123four", ""),
    );
    check_answer(
        "use-text",
        &[(
            "main.php",
            "<?php\nfor ($i = 0; $i < 2; $i++): ?>\n<li><?= $i ?></li>\n<?php if ($i): ?>last\n<?php else: ?>first\n<?php endif; endfor; switch (1): ?>\n<?php case 1: ?>one<?php endswitch ?>\nend\n",
        )],
        (0, "<li>0</li>\nfirst\n<li>1</li>\nlast\noneend\n", ""),
    );
}

/// What PHP refuses when it reads the script.
#[test]
fn stop_like_php() {
    check_answer(
        "break-outside",
        &[("main.php", "<?php\necho 1;\nbreak;\n")],
        (
            255,
            "\nFatal error: 'break' not in the 'loop' or 'switch' context in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "break-too-far",
        &[("main.php", "<?php\nwhile (1) {\n continue 2; }\n")],
        (
            255,
            "\nFatal error: Cannot 'continue' 2 levels in ROOT/main.php on line 3\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "break-zero",
        &[("main.php", "<?php\nwhile (1) { break 0; }\n")],
        (
            255,
            "\nFatal error: 'break' operator accepts only positive integers in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "break-variable",
        &[("main.php", "<?php\nwhile (1) { break $a; }\n")],
        (
            255,
            "\nFatal error: 'break' operator with non-integer operand is no longer supported in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "break-function",
        &[(
            "main.php",
            "<?php\nwhile (1) { } function stop() { continue; }\n",
        )],
        (
            255,
            "\nFatal error: 'continue' not in the 'loop' or 'switch' context in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "two-defaults",
        &[("main.php", "<?php\nswitch (1) { default: default: }\n")],
        (
            255,
            "\nFatal error: Switch statements may only contain one default clause in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "two-default-arms",
        &[(
            "main.php",
            "<?php\necho match (1) { default => 1, default => 2 };\n",
        )],
        (
            255,
            "\nFatal error: Match expressions may only contain one default arm in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "goto-nowhere",
        &[("main.php", "<?php\ngoto missing;\n")],
        (
            255,
            "\nFatal error: 'goto' to undefined label 'missing' in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "goto-loop",
        &[("main.php", "<?php\ngoto inside; while (0) { inside: }\n")],
        (
            255,
            "\nFatal error: 'goto' into loop or switch statement is disallowed in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "goto-switch",
        &[(
            "main.php",
            "<?php\ngoto inside; switch (0) { case 1: inside: }\n",
        )],
        (
            255,
            "\nFatal error: 'goto' into loop or switch statement is disallowed in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "goto-function",
        &[("main.php", "<?php\nhere: function go() { goto here; }\n")],
        (
            255,
            "\nFatal error: 'goto' to undefined label 'here' in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "label-twice",
        &[("main.php", "<?php\na: a:\n")],
        (
            255,
            "\nFatal error: Label 'a' already defined in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "const-call",
        &[("main.php", "<?php\nconst A = rand(1, 2);\n")],
        (
            255,
            "\nFatal error: Constant expression contains invalid operations in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "const-true",
        &[("main.php", "<?php\nconst TRUE = 1;\n")],
        (
            255,
            "\nFatal error: Cannot redeclare constant 'TRUE' in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "strict-late",
        &[("main.php", "<?php\necho 1; declare(strict_types=1);\n")],
        (
            255,
            "\nFatal error: strict_types declaration must be the very first statement in the script in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "strict-two",
        &[("main.php", "<?php\ndeclare(strict_types=2);\n")],
        (
            255,
            "\nFatal error: strict_types declaration must have 0 or 1 as its value in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "strict-block",
        &[("main.php", "<?php\ndeclare(strict_types=1) { }\n")],
        (
            255,
            "\nFatal error: strict_types declaration must not use block mode in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
    check_answer(
        "strict-value",
        &[("main.php", "<?php\ndeclare(strict_types=1 + $a);\n")],
        (
            255,
            "\nFatal error: declare(strict_types) value must be a literal in ROOT/main.php on line 2\nStack trace:\n#0 {main}\n",
            "",
        ),
    );
}

/// What is a syntax mistake, or not here yet, in nphp's own words.
#[test]
fn refuse_other_forms() {
    check_answer(
        "foreach",
        &[("main.php", "<?php\nforeach ($a as $b) { }\n")],
        (
            255,
            "",
            "nphp: not supported: the keyword \"foreach\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "try",
        &[("main.php", "<?php\ntry { } finally { }\n")],
        (
            255,
            "",
            "nphp: not supported: the keyword \"try\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "exit-value",
        &[("main.php", "<?php\nexit 3;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected number 3, expecting \";\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "const-inside",
        &[("main.php", "<?php\nif (1) { const A = 1; }\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"const\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "declare-ticks",
        &[("main.php", "<?php\ndeclare(ticks=1);\n")],
        (
            255,
            "",
            "nphp: not supported: declare(ticks=...) in main.php on line 2\n",
        ),
    );
    check_answer(
        "else-if-colon",
        &[("main.php", "<?php\nif (0): else if (1): endif;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"if\", expecting \":\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "elseif-colon",
        &[("main.php", "<?php\nif (0) { } elseif (1): endif;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \":\", expecting a value in main.php on line 2\n",
        ),
    );
    check_answer(
        "stray-case",
        &[("main.php", "<?php\ncase 1:\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"case\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "stray-endif",
        &[("main.php", "<?php\nendif;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"endif\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "switch-text",
        &[(
            "main.php",
            "<?php\nswitch (1): ?> a <?php case 1: endswitch;\n",
        )],
        (
            255,
            "",
            "nphp: syntax error: unexpected text outside the PHP tags, expecting \"case\" or \"default\" or \"endswitch\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "switch-statement",
        &[("main.php", "<?php\nswitch (1) { echo 1; }\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"echo\", expecting \"case\" or \"default\" or \"}\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "unclosed",
        &[("main.php", "<?php\nwhile (1): echo 1;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected end of file, expecting \"endwhile\" in main.php on line 3\n",
        ),
    );
    check_answer(
        "keyword-label",
        &[("main.php", "<?php\ngoto if;\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"if\", expecting a label in main.php on line 2\n",
        ),
    );
    check_answer(
        "match-no-arrow",
        &[("main.php", "<?php\necho match (1) { 1 };\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"}\", expecting \"=>\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "for-two",
        &[("main.php", "<?php\nfor ($i = 0; $i < 3) { }\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \")\", expecting \";\" in main.php on line 2\n",
        ),
    );
    check_answer(
        "do-no-end",
        &[("main.php", "<?php\ndo { } while (0)\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected end of file, expecting \";\" in main.php on line 3\n",
        ),
    );
    check_answer(
        "function-inside",
        &[("main.php", "<?php\n{ function f() { } }\n")],
        (
            255,
            "",
            "nphp: not supported: a function declared inside if, while, for or another function in main.php on line 2\n",
        ),
    );
    check_answer(
        "declare-exit",
        &[("main.php", "<?php\nfunction exit() { }\n")],
        (
            255,
            "",
            "nphp: syntax error: unexpected \"exit\", expecting a function's name in main.php on line 2\n",
        ),
    );
}
