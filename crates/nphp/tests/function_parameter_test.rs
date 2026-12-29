//! The parameters of the functions epics 16 to 18 bring, as PHP 8.5.13
//! has them: the test asks PHP's Reflection for each function's
//! parameters (their names, types and default values), then calls the
//! function in ways that show them in PHP's messages: with too few
//! values, with one too many, with each value of a wrong type, and with
//! only the values it needs. nphp must answer each call as PHP does, in
//! both modes, byte for byte. A second test gives the values of every
//! function nphp has by the names of their parameters (epic 19, story 1).
//!
//! It needs PHP, so it runs only when asked, in the comparison image (CI
//! does this on every pull request) or on any machine with PHP 8.5:
//!
//! ```text
//! cargo test --test function_parameter_test -- --ignored --nocapture
//! ```
//!
//! `PHP_BINARY` names another PHP than the `php` in PATH.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;
use common::RunLimit;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The functions of epics 16 to 18 and 20 that the scripts call, story by
/// story.
const FUNCTION_NAMES: &[&str] = &[
    "error_reporting",
    "trigger_error",
    "user_error",
    "error_log",
    "set_error_handler",
    "restore_error_handler",
    "get_error_handler",
    "register_shutdown_function",
    "ini_get",
    "ini_set",
    "ini_alter",
    "ini_restore",
    "get_cfg_var",
    "php_ini_loaded_file",
    "php_ini_scanned_files",
    "ini_parse_quantity",
    "memory_get_usage",
    "memory_get_peak_usage",
    "memory_reset_peak_usage",
    "set_time_limit",
    "exit",
    "die",
    "count",
    "sizeof",
    "current",
    "key",
    "next",
    "prev",
    "reset",
    "end",
    "pos",
    "func_get_args",
    "call_user_func_array",
    "compact",
    "extract",
    "get_defined_vars",
    "get_included_files",
    "get_required_files",
    "get_defined_functions",
    "get_defined_constants",
    "abs",
    "ceil",
    "floor",
    "round",
    "sqrt",
    "pow",
    "fpow",
    "intdiv",
    "fmod",
    "fdiv",
    "exp",
    "log",
    "log10",
    "pi",
    "hypot",
    "deg2rad",
    "rad2deg",
    "min",
    "max",
    "is_finite",
    "is_infinite",
    "is_nan",
    "bindec",
    "decbin",
    "hexdec",
    "dechex",
    "octdec",
    "decoct",
    "base_convert",
    "mt_rand",
    "mt_srand",
    "srand",
    "rand",
    "random_int",
    "random_bytes",
    "getrandmax",
    "mt_getrandmax",
    "lcg_value",
];

/// The functions nphp has beside those.
const OTHER_FUNCTION_NAMES: &[&str] = &[
    "function_exists",
    "is_callable",
    "call_user_func",
    "func_num_args",
    "func_get_arg",
    "define",
    "defined",
    "constant",
    "count",
    "sizeof",
    "is_array",
    "is_bool",
    "is_double",
    "is_float",
    "is_int",
    "is_integer",
    "is_long",
    "is_null",
    "is_numeric",
    "is_object",
    "is_resource",
    "is_scalar",
    "is_string",
    "is_countable",
    "is_iterable",
    "gettype",
    "get_debug_type",
    "intval",
    "floatval",
    "doubleval",
    "boolval",
    "strval",
];

/// What nphp says it doesn't have yet, whether the value has a name or
/// not: these parameters are given no value.
const REFUSED_PARAMETER_ITEMS: &[(&str, &str)] = &[
    ("is_callable", "syntax_only"),
    ("define", "case_insensitive"),
];

/// The functions that give a number of their own, nphp's use of memory
/// (story 5) or a random one: the scripts print whether it is above 0,
/// which PHP's is too (a random one is 0 once in 2 billion runs).
const OWN_NUMBER_NAMES: &[&str] = &[
    "memory_get_usage",
    "memory_get_peak_usage",
    "lcg_value",
    "mt_rand",
    "rand",
];

/// A value that a parameter takes without a message, where the one its
/// type gives would not do: `trigger_error`'s level must be one of the
/// user's, `error_log`'s type 0 and 4 write on the error output, and
/// `register_shutdown_function` needs a function that exists; the
/// settings' functions take a setting nphp has, with a value it takes.
const GOOD_VALUE_ITEMS: &[(&str, &str)] = &[
    ("trigger_error:error_level", "E_USER_NOTICE"),
    ("user_error:error_level", "E_USER_NOTICE"),
    ("error_log:message_type", "4"),
    ("register_shutdown_function:callback", "'error_reporting'"),
    ("ini_get:option", "'display_errors'"),
    ("ini_set:option", "'display_errors'"),
    ("ini_set:value", "'1'"),
    ("ini_alter:option", "'display_errors'"),
    ("ini_alter:value", "'1'"),
    ("ini_restore:option", "'display_errors'"),
    ("get_cfg_var:option", "'display_errors'"),
    ("ini_parse_quantity:shorthand", "'1K'"),
    ("memory_get_usage:real_usage", "true"),
    ("memory_get_peak_usage:real_usage", "true"),
    ("call_user_func_array:callback", "'error_reporting'"),
    ("call_user_func_array:args", "$no_items"),
    ("compact:var_name", "'item_list'"),
    ("compact:var_names", "'no_items'"),
    ("extract:prefix", "'made'"),
    // Epic 20, story 6: no division by 0, a base there is, the same
    // number at both ends of a random one's range, and no bytes.
    ("intdiv:num2", "3"),
    ("log:num", "8"),
    ("log:base", "2"),
    ("log10:num", "8"),
    ("fmod:num2", "3"),
    ("round:mode", "1"),
    ("bindec:binary_string", "'101'"),
    ("hexdec:hex_string", "'1f'"),
    ("octdec:octal_string", "'17'"),
    ("base_convert:num", "'1f'"),
    ("base_convert:from_base", "16"),
    ("base_convert:to_base", "2"),
    ("mt_rand:min", "7"),
    ("mt_rand:max", "7"),
    ("rand:min", "7"),
    ("rand:max", "7"),
    ("random_int:min", "7"),
    ("random_int:max", "7"),
    ("min:values", "5"),
    ("max:values", "5"),
];

/// One parameter, as PHP's Reflection gives it.
#[derive(Debug)]
struct ParameterShape {
    parameter_name: String,
    type_name: String,
    /// Not `...$args`, nor one the function writes to.
    takes_value: bool,
}

/// One function: its name, how many values it needs, and its
/// parameters.
#[derive(Debug)]
struct FunctionShape {
    function_name: String,
    required_count: usize,
    parameter_items: Vec<ParameterShape>,
}

fn find_php_binary() -> PathBuf {
    PathBuf::from(std::env::var("PHP_BINARY").unwrap_or_else(|_| "php".to_string()))
}

fn run_program(program_path: &Path, argument_items: &[&str], working_folder: &Path) -> Output {
    Command::new(program_path)
        .args(argument_items)
        .current_dir(working_folder)
        .output_within_limit()
        .unwrap_or_else(|run_error| panic!("{}: {run_error}", program_path.display()))
}

/// Asks PHP for the functions' parameters: one line each,
/// `name|required|parameter:type|...`.
fn read_function_shapes(function_names: &[&str]) -> Vec<FunctionShape> {
    let reflection_code = format!(
        "foreach ([{}] as $function_name) {{ $function_view = new ReflectionFunction($function_name); echo $function_name, ';', $function_view->getNumberOfRequiredParameters(); foreach ($function_view->getParameters() as $parameter_view) {{ echo ';', $parameter_view->getName(), ':', (int) ($parameter_view->isVariadic() || $parameter_view->isPassedByReference()), $parameter_view->getType(); }} echo \"\\n\"; }}",
        function_names
            .iter()
            .map(|function_name| format!("'{function_name}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let php_output = run_program(
        &find_php_binary(),
        &["-n", "-r", &reflection_code],
        &std::env::temp_dir(),
    );
    assert!(
        php_output.status.success(),
        "PHP's Reflection: {}",
        String::from_utf8_lossy(&php_output.stderr)
    );
    String::from_utf8_lossy(&php_output.stdout)
        .lines()
        .map(|shape_line| {
            // `;` between the parts: a type may have `|` in it.
            let mut shape_parts = shape_line.split(';');
            let function_name = shape_parts.next().expect("a name").to_string();
            let required_count = shape_parts
                .next()
                .and_then(|count_text| count_text.parse().ok())
                .expect("a count");
            let parameter_items = shape_parts
                .map(|parameter_text| {
                    let (parameter_name, type_name) =
                        parameter_text.split_once(':').expect("name:type");
                    ParameterShape {
                        parameter_name: parameter_name.to_string(),
                        type_name: type_name[1..].to_string(),
                        takes_value: type_name.starts_with('0'),
                    }
                })
                .collect();
            FunctionShape {
                function_name,
                required_count,
                parameter_items,
            }
        })
        .collect()
}

/// A value the parameter takes with no message.
fn find_good_value(function_name: &str, parameter_shape: &ParameterShape) -> String {
    let value_key = format!("{function_name}:{}", parameter_shape.parameter_name);
    if let Some((_, good_value)) = GOOD_VALUE_ITEMS
        .iter()
        .find(|(item_key, _)| *item_key == value_key)
    {
        return good_value.to_string();
    }
    match parameter_shape.type_name.as_str() {
        "string" => "'text'".to_string(),
        "int" | "string|int" => "0".to_string(),
        "float" | "int|float" => "1.5".to_string(),
        "mixed" => "4".to_string(),
        "bool" => "true".to_string(),
        "array" | "array|object" | "object|array" | "Countable|array" => "$item_list".to_string(),
        _ => "null".to_string(),
    }
}

/// A value of a wrong type for the parameter, which PHP names with the
/// parameter's number, name and type; none for `?string`.
fn find_wrong_value(parameter_shape: &ParameterShape) -> Option<&'static str> {
    match parameter_shape.type_name.as_str() {
        "string" | "string|int" => Some("null"),
        "int" | "?int" | "float" | "int|float" => Some("'not a number'"),
        // A variable: some take their array by reference.
        "array" | "array|object" | "object|array" | "Countable|array" => Some("$whole_number"),
        "bool" => Some("[]"),
        _ => None,
    }
}

/// The calls that show a function's parameters, each a script.
fn create_probe_scripts(function_shape: &FunctionShape) -> Vec<(String, String)> {
    let function_name = &function_shape.function_name;
    let good_values: Vec<String> = function_shape
        .parameter_items
        .iter()
        .map(|parameter_shape| find_good_value(function_name, parameter_shape))
        .collect();
    let compared_part = if OWN_NUMBER_NAMES.contains(&function_name.as_str()) {
        " > 0"
    } else {
        ""
    };
    let make_script = |argument_items: &[String]| {
        format!(
            "<?php\n$item_list = ['first' => 1, 2];\n$no_items = [];\n$whole_number = 5;\necho \"start\\n\";\necho {function_name}({}){compared_part}, \"|\\n\";\necho \"end\\n\";\n",
            argument_items.join(", ")
        )
    };
    let mut probe_items = Vec::new();
    if function_shape.required_count > 0 {
        probe_items.push((
            "too few".to_string(),
            make_script(&good_values[..function_shape.required_count - 1]),
        ));
    }
    let mut extra_values = good_values.clone();
    extra_values.push("1".to_string());
    probe_items.push(("one too many".to_string(), make_script(&extra_values)));
    probe_items.push((
        "only what it needs".to_string(),
        make_script(&good_values[..function_shape.required_count]),
    ));
    for (parameter_index, parameter_shape) in function_shape.parameter_items.iter().enumerate() {
        if let Some(wrong_value) = find_wrong_value(parameter_shape) {
            let mut probe_values = good_values[..parameter_index + 1].to_vec();
            probe_values[parameter_index] = wrong_value.to_string();
            probe_items.push((
                format!("${} of a wrong type", parameter_shape.parameter_name),
                make_script(&probe_values),
            ));
            // No parameter with such a type takes an array.
            probe_values[parameter_index] = "[1]".to_string();
            probe_items.push((
                format!("${} given an array", parameter_shape.parameter_name),
                make_script(&probe_values),
            ));
        }
    }
    probe_items
}

/// Calls that give values by name: all of them, the last first; each one
/// alone, which leaves the others out; one the function doesn't have; one
/// that has a value already; written in the script, by `$name(...)` and
/// by `call_user_func`.
fn create_name_scripts(function_shape: &FunctionShape) -> Vec<(String, String)> {
    let function_name = &function_shape.function_name;
    let named_values: Vec<(&str, String)> = function_shape
        .parameter_items
        .iter()
        .filter(|parameter_shape| {
            parameter_shape.takes_value
                && !REFUSED_PARAMETER_ITEMS.contains(&(
                    function_name.as_str(),
                    parameter_shape.parameter_name.as_str(),
                ))
        })
        .map(|parameter_shape| {
            (
                parameter_shape.parameter_name.as_str(),
                format!(
                    "{}: {}",
                    parameter_shape.parameter_name,
                    find_good_value(function_name, parameter_shape)
                ),
            )
        })
        .collect();
    let all_values: Vec<&str> = named_values
        .iter()
        .rev()
        .map(|(_, named_value)| named_value.as_str())
        .collect();
    // PHP has them only as calls written in the script, and nphp refuses a
    // wrong name there when it reads the script.
    let has_own_scope = function_name.starts_with("func_");
    let mut value_items = vec![("all by name".to_string(), all_values.join(", "))];
    if !has_own_scope {
        value_items.push(("an unknown name".to_string(), "zz_unknown: 1".to_string()));
    }
    for (parameter_name, named_value) in &named_values {
        // rand() with one value is a function nphp doesn't have yet.
        if function_name == "rand" && *parameter_name == "min" {
            continue;
        }
        value_items.push((format!("only ${parameter_name}"), named_value.clone()));
    }
    if let Some((parameter_name, named_value)) = named_values.first()
        && !has_own_scope
    {
        value_items.push((
            format!("${parameter_name} twice"),
            format!("'error_reporting', {named_value}"),
        ));
    }
    let compared_part = if OWN_NUMBER_NAMES.contains(&function_name.as_str()) {
        " > 0"
    } else {
        ""
    };
    // `compact`, `extract` and `get_defined_vars` work on the variables
    // of the code that calls them, so PHP refuses them through a name
    // ("Cannot call compact() dynamically"), and nphp refuses that form
    // before PHP's checks of the values. `next`, `prev`, `reset` and `end`
    // take their array by reference, which nphp doesn't have through a
    // name in a variable yet (epic 18, story 4's known difference).
    let is_written_only = has_own_scope
        || matches!(
            function_name.as_str(),
            "compact" | "extract" | "get_defined_vars"
        );
    let is_refused_by_variable =
        matches!(function_name.as_str(), "next" | "prev" | "reset" | "end");
    let call_forms: &[(&str, &str)] = if is_written_only {
        &[("", "NAME(VALUES)")]
    } else if is_refused_by_variable {
        &[
            ("", "NAME(VALUES)"),
            (" by call_user_func()", "call_user_func('NAME', VALUES)"),
        ]
    } else {
        &[
            ("", "NAME(VALUES)"),
            (" by $name()", "$function_name(VALUES)"),
            (" by call_user_func()", "call_user_func('NAME', VALUES)"),
        ]
    };
    let mut probe_items = Vec::new();
    for (form_name, call_form) in call_forms {
        for (value_name, value_text) in &value_items {
            // No value to give, or call_user_func calling itself.
            if call_form.starts_with("call_user_func")
                && (value_text.is_empty() || function_name == "call_user_func")
            {
                continue;
            }
            let call_text = call_form
                .replace("NAME", function_name)
                .replace("VALUES", value_text);
            let result_text = if function_name == "count" || function_name == "is_callable" {
                call_text
            } else {
                format!("({call_text}){compared_part} === null ? 'null' : 'a value'")
            };
            probe_items.push((
                format!("{value_name}{form_name}"),
                format!(
                    "<?php\n$item_list = ['first' => 1, 2];\n$no_items = [];\n$whole_number = 5;\n$function_name = '{function_name}';\necho \"start\\n\";\necho {result_text}, \"|\\n\";\necho \"end\\n\";\n"
                ),
            ));
        }
    }
    probe_items
}

/// What a run printed and how it ended.
fn describe_run(run_output: &Output) -> (String, String, Option<i32>) {
    (
        String::from_utf8_lossy(&run_output.stdout).into_owned(),
        String::from_utf8_lossy(&run_output.stderr).into_owned(),
        run_output.status.code(),
    )
}

#[test]
#[ignore = "needs PHP 8.5; run with --ignored"]
fn take_parameters_as_php() {
    check_probe_scripts("values", FUNCTION_NAMES, create_probe_scripts);
}

#[test]
#[ignore = "needs PHP 8.5; run with --ignored"]
fn take_names_as_php() {
    let function_names: Vec<&str> = FUNCTION_NAMES
        .iter()
        .chain(OTHER_FUNCTION_NAMES)
        .copied()
        .collect();
    check_probe_scripts("names", &function_names, create_name_scripts);
}

/// Runs the scripts `create_scripts` makes for each function with PHP and
/// with nphp in both modes: the answers must be the same.
fn check_probe_scripts(
    test_name: &str,
    function_names: &[&str],
    create_scripts: impl Fn(&FunctionShape) -> Vec<(String, String)>,
) {
    let nphp_binary = Path::new(env!("CARGO_BIN_EXE_nphp"));
    let work_folder = std::env::temp_dir().join(format!(
        "nphp-function-parameter-{test_name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&work_folder);
    std::fs::create_dir_all(&work_folder).expect("a folder");
    let work_text = work_folder.to_string_lossy().into_owned();
    let function_shapes = read_function_shapes(function_names);
    assert_eq!(
        function_shapes.len(),
        function_names.len(),
        "{function_shapes:?}"
    );
    let mut failure_items = Vec::new();
    let mut probe_count = 0;
    for function_shape in &function_shapes {
        for (probe_name, script_text) in create_scripts(function_shape) {
            probe_count += 1;
            std::fs::write(work_folder.join("probe.php"), &script_text).expect("a script");
            let php_answer = describe_run(&run_program(
                &find_php_binary(),
                &["-n", "probe.php"],
                &work_folder,
            ));
            let interpreter_answer = describe_run(&run_program(
                nphp_binary,
                &["-n", "probe.php"],
                &work_folder,
            ));
            let compile_output = run_program(
                nphp_binary,
                &["compile", "-n", "probe.php", "-o", "probe"],
                &work_folder,
            );
            let program_answer = if compile_output.status.success() {
                describe_run(&run_program(
                    &work_folder.join("probe"),
                    &["--root", &work_text],
                    &std::env::temp_dir(),
                ))
            } else {
                describe_run(&compile_output)
            };
            for (mode_name, mode_answer) in [
                ("interpreter", &interpreter_answer),
                ("compiler", &program_answer),
            ] {
                if *mode_answer != php_answer {
                    failure_items.push(format!(
                        "{}, {probe_name} ({mode_name} mode):\n{script_text}PHP: {php_answer:?}\nnphp: {mode_answer:?}",
                        function_shape.function_name
                    ));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work_folder);
    println!("{probe_count} calls answered as PHP answers them");
    assert!(failure_items.is_empty(), "{}", failure_items.join("\n\n"));
}
