//! Strings in every written form, epic 17 (#127), story 5, in both modes:
//! variables inside them, heredoc and nowdoc, every escape, one character
//! read and changed, and where PHP warns or stops. Each answer is what
//! `php -n` 8.5.13 gives; more are in
//! `comparison/same_output/string_forms.php`.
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
        std::env::temp_dir().join(format!("nphp-string-{}-{test_name}", std::process::id()));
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

/// Variables inside `"..."` and heredocs: `$name`, `{$name}`, `${name}`
/// with PHP's deprecation, one character, and a `$` or `{` that starts none.
#[test]
fn write_variables_like_php() {
    check_answer(
        "simple",
        &[(
            "main.php",
            "<?php\n$a = 'A'; $n = 5; $f = 1.5; $t = true; $z = null;\necho \"$a {$a} $n-$f-$t-$z.\", \"{$n}px $a[0] {$a[0]} $a[-1] $\", \" { $a } \\$a {\\$a} \\{$a}\", \"\\n\";\necho \"$a$n$f$a$n$f$a$n$f$a$n$f\", \"{$a}s $as\", \"\\n\";\n$v = 'a'; echo \"{$$v} {${'v'}} ${$v}\", \"\\n\";\n",
        )],
        (
            0,
            "\nDeprecated: Using ${expr} (variable variables) in strings is deprecated, use {${expr}} instead in ROOT/main.php on line 5\nA A 5-1.5-1-.5px A A A $ { A } $a {$a} \\{A}\nA51.5A51.5A51.5A51.5\nWarning: Undefined variable $as in ROOT/main.php on line 4\nAs \nA a A\n",
            "",
        ),
    );
    check_answer(
        "deprecated",
        &[(
            "main.php",
            "<?php\necho \"start\\n\";\n$a = 'AB';\necho \"${a}\", \"${a[1]}\",\n    \"x ${a}\";\n",
        )],
        (
            0,
            "\nDeprecated: Using ${var} in strings is deprecated, use {$var} instead in ROOT/main.php on line 4\n\nDeprecated: Using ${var} in strings is deprecated, use {$var} instead in ROOT/main.php on line 4\n\nDeprecated: Using ${var} in strings is deprecated, use {$var} instead in ROOT/main.php on line 5\nstart\nABBx AB",
            "",
        ),
    );
    check_answer(
        "nested",
        &[(
            "main.php",
            "<?php\nfunction wrap_text($t) { return \"<$t>\"; }\n$wrap = 'wrap_text'; $a = 'x';\necho \"{$wrap(\"in {$wrap(\"$a$a\")} {$wrap('y')}\")} $a\", \"\\n\";\n",
        )],
        (0, "<in <xx> <y>> x\n", ""),
    );
    check_answer(
        "undefined",
        &[(
            "main.php",
            "<?php\nfunction show_line($level, $message, $file, $line) { echo \"[$level $message $line]\"; return true; }\nset_error_handler('show_line');\n$n = NAN;\necho \"$u$n\n$v {$w[0]} $n\";\n",
        )],
        (
            0,
            "[2 Undefined variable $u 5][2 unexpected NAN value was coerced to string 5][2 Undefined variable $v 6][2 Undefined variable $w 6][2 Trying to access array offset on null 6][2 unexpected NAN value was coerced to string 6]NAN\n  NAN",
            "",
        ),
    );
    check_answer(
        "many-turns",
        &[(
            "main.php",
            "<?php\nfor ($i = 8; $i < 12; $i++) { $t = \"n{$i}\"; $u = \"$t and $t\"; $t = \"$t$t$i\"; $v = \"$u\"; echo \"$t $u $v\\n\"; }\n",
        )],
        (
            0,
            "n8n88 n8 and n8 n8 and n8\nn9n99 n9 and n9 n9 and n9\nn10n1010 n10 and n10 n10 and n10\nn11n1111 n11 and n11 n11 and n11\n",
            "",
        ),
    );
}

/// Heredoc and nowdoc: the closing line's indentation is taken off every
/// line, after the text is read and before its escapes are.
#[test]
fn write_heredocs_like_php() {
    check_answer(
        "forms",
        &[(
            "main.php",
            "<?php\n$a = 'A';\necho <<<TEXT\n  one $a\n    two {$a}s \\x41 \"q\" 'q'\n\n  TEXT . \"|\\n\", <<<'RAW'\n raw $a {$a} \\x41 \\\\\n RAW, \"|\\n\", <<<\"Q\"\nQs Q_ TEXT\nQ, \"|\", <<<E\nE, \"|\\n\";\n",
        )],
        (
            0,
            "one A\n  two As A \"q\" 'q'\n|\nraw $a {$a} \\x41 \\\\|\nQs Q_ TEXT||\n",
            "",
        ),
    );
    check_answer(
        "indentation-of-escapes",
        &[(
            "main.php",
            "<?php\necho <<<X\n\t\ta\\n  b\n\t\t$u[0]\n\n\t\tX;\n",
        )],
        (
            0,
            "\nWarning: Undefined variable $u in ROOT/main.php on line 4\n\nWarning: Trying to access array offset on null in ROOT/main.php on line 4\na\n  b\n\n",
            "",
        ),
    );
}

/// Every escape, what stays as written, and a string with any byte in it.
#[test]
fn read_escapes_like_php() {
    check_answer(
        "escapes",
        &[(
            "main.php",
            "<?php\necho \"\\x41\\x4g\\xg|\\101\\60\\8|\\u{41}\\u{e9}\\u{1F600}|\\q\\'\\\"\\$|\", '\\x41\\n\\'\\\\', \"\\n\";\n$c = \"\\e\\v\\f\\0\\t\\r\"; $o = '';\necho $c === \"\\x1b\\x0b\\x0c\\x00\\x09\\x0d\" ? \"same\" : \"other\", \"\\n\";\n",
        )],
        (0, "Ag\\xg|A0\\8|Aé😀|\\q\\'\"$|\\x41\\n'\\\nsame\n", ""),
    );
    check_answer(
        "overflow",
        &[(
            "main.php",
            "<?php\necho 'start ';\n\necho \"\\501\" === 'A' ? \"wraps\\n\" : \"no\\n\";\n",
        )],
        (
            0,
            "\nWarning: Octal escape sequence overflow \\501 is greater than \\377 in ROOT/main.php on line 4\nstart wraps\n",
            "",
        ),
    );
}

/// `$text[key]` read: from the end, with keys of every type, outside the
/// string, on values that are no strings, and compared where it is.
#[test]
fn read_characters_like_php() {
    check_answer(
        "read",
        &[(
            "main.php",
            "<?php\n$t = 'hello';\necho $t[0], $t[-1], $t['1'], $t[true], $t[1.7], 'lit'[2], \"x{$t}y\"[1], ($t . 'Z')[5], $t[0][0], \"\\n\";\necho $t[5] ?? 'none', $t['x'] ?? 'none', $q[0] ?? 'none', $t[1] ?? 'none', \"\\n\";\n$n = 5; $z = null;\necho $n[0], '|', $z[0], '|', $t[9], '|', $t[-9], \"|\\n\";\n",
        )],
        (
            0,
            "hoe\nWarning: String offset cast occurred in ROOT/main.php on line 3\ne\nWarning: String offset cast occurred in ROOT/main.php on line 3\nethZh\nnonenonenonee\n\nWarning: Trying to access array offset on int in ROOT/main.php on line 6\n|\nWarning: Trying to access array offset on null in ROOT/main.php on line 6\n|\nWarning: Uninitialized string offset 9 in ROOT/main.php on line 6\n|\nWarning: Uninitialized string offset -9 in ROOT/main.php on line 6\n|\n",
            "",
        ),
    );
    check_answer(
        "illegal-key",
        &[(
            "main.php",
            "<?php\n$t = 'hello';\necho $t['1x'];\necho $t['x'];\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nWarning: Illegal string offset \"1x\" in ROOT/main.php on line 3\ne\nFatal error: Uncaught TypeError: Cannot access offset of type string on string in ROOT/main.php:4\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 4\n",
            "",
        ),
    );
    check_answer(
        "compared",
        &[(
            "main.php",
            "<?php\nfunction look_at($t, $k) {\n    $r = '';\n    if ($t[$k] === 'n') { $r .= 'a'; } else { $r .= 'b'; }\n    if ('n' == $t[$k]) { $r .= 'c'; }\n    while ($t[$k] === 'n') { $r .= 'w'; $k++; }\n    return $r . ($t[0] !== 'n' ? 'T' : 'F');\n}\necho look_at('nine', 0), look_at('nine', -2), look_at('nine', '2'), look_at('an', 1), look_at(5, 0), \"\\n\";\n",
        )],
        (
            0,
            "acwFacwFacwF\nWarning: Uninitialized string offset 2 in ROOT/main.php on line 6\nacwT\nWarning: Trying to access array offset on int in ROOT/main.php on line 4\n\nWarning: Trying to access array offset on int in ROOT/main.php on line 5\n\nWarning: Trying to access array offset on int in ROOT/main.php on line 6\n\nWarning: Trying to access array offset on int in ROOT/main.php on line 7\nbT\n",
            "",
        ),
    );
}

/// `$text[key] = ...`: in this string only, past its end with spaces, the
/// first byte of what is given; and what PHP refuses.
#[test]
fn change_characters_like_php() {
    check_answer(
        "write",
        &[(
            "main.php",
            "<?php\n$t = 'hello'; $u = $t;\n$t[0] = 'J'; $t[-1] = 'y'; $t[7] = '!'; echo \"$t|$u\\n\";\necho $t[1] = 'abc', \"|$t\\n\";\n$t[-20] = 'x'; $t[1] = 7; $t[2.5] = true; echo \"$t\\n\";\n$n = 't'; $$n[0] = '#'; echo \"$t\\n\";\n$l = \"a long string that is over the short size\"; $m = $l; $l[40] = 'S'; $l[45] = '.'; echo \"$l|$m\\n\";\n",
        )],
        (
            0,
            "Jelly  !|hello\n\nWarning: Only the first byte will be assigned to the string offset in ROOT/main.php on line 4\na|Jally  !\n\nWarning: Illegal string offset -20 in ROOT/main.php on line 5\n\nWarning: String offset cast occurred in ROOT/main.php on line 5\nJ71ly  !\n#71ly  !\na long string that is over the short sizS    .|a long string that is over the short size\n",
            "",
        ),
    );
    check_answer(
        "unset-values",
        &[(
            "main.php",
            "<?php\nfunction f() { $t = 'abc'; $t[$k] = $v; }\nf();\n",
        )],
        (
            FAILURE_EXIT_CODE,
            "\nWarning: Undefined variable $k in ROOT/main.php on line 2\n\nWarning: String offset cast occurred in ROOT/main.php on line 2\n\nWarning: Undefined variable $v in ROOT/main.php on line 2\n\nFatal error: Uncaught Error: Cannot assign an empty string to a string offset in ROOT/main.php:2\nStack trace:\n#0 ROOT/main.php(3): f()\n#1 {main}\n  thrown in ROOT/main.php on line 2\n",
            "",
        ),
    );
    check_answer(
        "empty",
        &[("main.php", "<?php\n$t = 'abc';\n$t[1] = '';\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot assign an empty string to a string offset in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "append",
        &[("main.php", "<?php\n$t = 'abc';\n$t[] = 'd';\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: [] operator not supported for strings in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "increment",
        &[("main.php", "<?php\n$t = 'abc';\n$t[0]++;\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot increment/decrement string offsets in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "combine",
        &[("main.php", "<?php\n$t = 'abc';\n$t[0] .= 'x';\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot use assign-op operators with string offsets in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "nested-write",
        &[("main.php", "<?php\n$t = 'abc';\n$t[0][0] = 'x';\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot use string offset as an array in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
    check_answer(
        "number",
        &[("main.php", "<?php\n$t = 5;\n$t[0] = 'x';\necho $t;\n")],
        (
            FAILURE_EXIT_CODE,
            "\nFatal error: Uncaught Error: Cannot use a scalar value as an array in ROOT/main.php:3\nStack trace:\n#0 {main}\n  thrown in ROOT/main.php on line 3\n",
            "",
        ),
    );
}

/// The same forms in functions, included files and code from `eval`.
#[test]
fn run_everywhere_like_php() {
    check_answer(
        "places",
        &[
            (
                "main.php",
                "<?php\n$n = 'ab';\ninclude 'part.inc';\necho eval('$q = \"e${n}\"; $q[0] = \"E\"; return <<<X\n  $q $n[1]\n  X;'), $q, \"\\n\";\n",
            ),
            (
                "part.inc",
                "<?php\n$p = \"<$n>\";\n$p[0] = '[';\necho $p, <<<X\n  in {$n[1]} \\u{41}\n  X, \"\\n\";\n",
            ),
        ],
        (
            0,
            "[ab>in b A\n\nDeprecated: Using ${var} in strings is deprecated, use {$var} instead in ROOT/main.php(4) : eval()'d code on line 1\nEab bEab\n",
            "",
        ),
    );
}

/// What PHP refuses before anything runs, with its message and line, and
/// what nphp doesn't have yet.
#[test]
fn refuse_broken_strings() {
    for (test_name, script_text, error_text) in [
        (
            "codepoint",
            "<?php\n\necho \"\\u{zz}\";",
            "nphp: syntax error: Invalid UTF-8 codepoint escape sequence in main.php on line 3\n",
        ),
        (
            "codepoint-large",
            "<?php echo \"\\u{110000}\";",
            "nphp: syntax error: Invalid UTF-8 codepoint escape sequence: Codepoint too large in main.php on line 1\n",
        ),
        (
            "indentation",
            "<?php\necho <<<A\n  a\n b\n  A;",
            "nphp: syntax error: Invalid body indentation level (expecting an indentation level of at least 2) in main.php on line 4\n",
        ),
        (
            "mixed-indentation",
            "<?php\necho <<<A\n  a\n\tb\n  A;",
            "nphp: syntax error: Invalid indentation - tabs and spaces cannot be mixed in main.php on line 4\n",
        ),
        (
            "open-heredoc",
            "<?php\necho <<<A\na",
            "nphp: syntax error: a heredoc that is never closed in main.php on line 3\n",
        ),
        (
            "open-string",
            "<?php\necho \"{$a\";",
            "nphp: syntax error: a string in quotes that is never closed in main.php on line 2\n",
        ),
        (
            "quoted-key",
            "<?php echo \"$a['x']\";",
            "nphp: syntax error: an offset inside a string that is not a whole number, a name or a variable (\"$text[0]\") in main.php on line 1\n",
        ),
        (
            "property",
            "<?php $a = 1; echo \"$a->b\";",
            "nphp: not supported: an object's property inside a string (\"$name->property\") in main.php on line 1\n",
        ),
    ] {
        check_answer(
            test_name,
            &[("main.php", script_text)],
            (FAILURE_EXIT_CODE, "", error_text),
        );
    }
}

/// `'<text>' . $value` built where the target is: a string another
/// variable shares stays as it was, the right side may be the target's
/// own old string, and a long string becomes a short one. The output is
/// PHP 8.5's.
#[test]
fn join_into_the_target() {
    check_answer(
        "join-in-place",
        &[(
            "main.php",
            r#"<?php
for ($turn = 0; $turn < 4; $turn++) {
    $joined = 'part_' . $turn;
    $copy = $joined;
    $joined = 'other_' . $turn;
    $text = 'abc';
    $joined_text = 'x_' . $text;
    $text = 'z_' . $text;
    $long = 'a much longer piece of text that does not fit in a short string ' . $turn;
    $short = 'p' . $turn;
    $long = 's' . $turn;
    echo $copy, ' ', $joined, ' ', $joined_text, ' ', $text, ' ', $long, ' ', $short, "\n";
}
"#,
        )],
        (
            0,
            r#"part_0 other_0 x_abc z_abc s0 p0
part_1 other_1 x_abc z_abc s1 p1
part_2 other_2 x_abc z_abc s2 p2
part_3 other_3 x_abc z_abc s3 p3
"#,
            "",
        ),
    );
}
