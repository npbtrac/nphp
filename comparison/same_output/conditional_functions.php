<?php
// Functions declared only in some runs (epic 19, story 6): inside if,
// loops, switch and other functions, in included files and in eval. Such
// a function exists once its line has run.

// The common polyfill, for a name of PHP's and one of the script's.
if (!function_exists('str_contains')) {
    function str_contains($whole_text, $part_text) { return 'never declared'; }
}
if (!function_exists('make_label')) {
    function make_label($label_value) { return 'label ' . $label_value; }
}
if (!function_exists('make_label')) {
    function make_label($label_value) { return 'never ' . $label_value; }
}
echo make_label(3), ' ', MAKE_LABEL(4), "\n";

// Functions of PHP's exist, whether nphp can call them or not.
$name_text = 'strlen';
echo function_exists($name_text), is_callable($name_text), function_exists('STR_CONTAINS'),
    function_exists('\preg_match'), function_exists('mb_strlen'), function_exists('array_first'),
    function_exists('sodium_pad') ? 'y' : 'n', function_exists('curl_init') ? 'y' : 'n',
    function_exists('fastcgi_finish_request') ? 'y' : 'n', function_exists('echo') ? 'y' : 'n',
    function_exists('exit') ? 'y' : 'n', function_exists('cli_set_process_title') ? 'y' : 'n', "\n";

// Before and after the line ran, seen in each way.
$later_name = 'add_later';
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    if ($turn_index == 2) {
        function add_later($first_number, $second_number) { return $first_number + $second_number; }
    }
    echo $turn_index, function_exists('add_later') ? ' found' : ' not found',
        is_callable('ADD_Later') ? ' callable' : ' not callable',
        function_exists($later_name) ? ' ' . $later_name(1, $turn_index) : '', "\n";
}
echo add_later(1, 2), call_user_func('Add_Later', 3, 4), "\n";

// One name, several bodies.
$chosen_case = rand(2, 2);
if ($chosen_case == 1) {
    function pick_one($a) { return 'one' . $a; }
} elseif ($chosen_case == 2) {
    function pick_one($a, $b) { return 'two' . $a . $b . func_num_args(); }
} else {
    function Pick_One() { return 'other'; }
}
echo pick_one('x', 'y', 'z'), ' ', Pick_One(1, 2), "\n";
switch ($chosen_case) {
    case 1: function pick_two() { return __FUNCTION__ . 1; } break;
    case 2: function PICK_two() { return __FUNCTION__ . 2; } break;
    default: function pick_two() { return __FUNCTION__ . 3; }
}
echo pick_two(), "\n";
if ($chosen_case == 1): function pick_three() { return 'a'; } else: function pick_three() { return 'b'; } endif;
echo pick_three(), "\n";

// Each kind of loop; braces alone declare from the start.
while (true) { function in_while() { return 'while'; } break; }
do { function in_do() { return 'do'; } } while (false);
echo in_while(), in_do(), in_braces(), "\n";
{ { function in_braces() { return 'braces'; } } }

// Jumped over, then back to.
goto after_jump;
jumped_part:
if (true) { function jumped_over() { return 'jumped'; } }
echo jumped_over(), "\n";
goto jump_end;
after_jump:
echo function_exists('jumped_over') ? 'y' : 'n', "\n";
goto jumped_part;
jump_end:

// Functions in functions.
function make_outer($outer_value) {
    $kept_value = 'outer';
    function make_middle($middle_value) {
        $kept_value = 'middle';
        if ($middle_value) {
            function make_inner() { return __FUNCTION__; }
        } else {
            function make_other() { return __FUNCTION__; }
        }
        return $kept_value;
    }
    return $kept_value . $outer_value;
}
echo function_exists('make_middle') ? 'y' : 'n';
echo make_outer(1), function_exists('make_middle') ? 'y' : 'n', function_exists('make_inner') ? 'y' : 'n';
echo make_middle(true), make_inner(), function_exists('make_other') ? 'y' : 'n', "\n";

// Recursion, in a direct call and by name.
if ($chosen_case) {
    function count_down($step_count) { return $step_count ? 1 + count_down($step_count - 1) : 0; }
    function count_named($step_count) { $f = __FUNCTION__; return $step_count ? 1 + $f($step_count - 1) : 0; }
}
echo count_down(5000), ' ', count_named(5000), "\n";

// Of two files that declare the same names, one is included.
if ($chosen_case == 2) {
    include __DIR__ . '/conditional_functions_1.inc';
} else {
    include __DIR__ . '/conditional_functions_2.inc';
}
echo name_file(), ' ', name_nested(), ' ', function_exists('only_second') ? 'y' : 'n', "\n";

// The same in a file whose name is worked out, and in eval.
$file_number = rand(3, 3);
include __DIR__ . '/conditional_functions_' . $file_number . '.inc';
echo triple_number(5), ' ', use_helper(6), ' ', use_helper(7), "\n";
eval('if (!function_exists("triple_number")) { function triple_number() { return "never"; } }
if (!function_exists("eval_sum")) { function eval_sum($n) { return $n ? $n + eval_sum($n - 1) : 0; } }
function eval_outer() { function eval_inner() { return "inner" . make_label(9); } return "outer"; }');
echo triple_number(6), ' ', eval_sum(100), ' ', eval_outer(), ' ', eval_inner(), "\n";
echo eval('return make_label(8) . pick_two() . triple_number(2);'), "\n";

// A handler and functions for the end, declared in some runs.
if (true) {
    function show_warning($error_level, $error_message) {
        echo 'handled: ', $error_message, "\n";
        return true;
    }
    function show_end() {
        echo 'end ', make_label('last'), "\n";
        function show_very_end() { echo 'very end', "\n"; }
        register_shutdown_function('show_very_end');
    }
}
set_error_handler('show_warning');
echo $missing_value, "\n";
register_shutdown_function('show_end');
register_shutdown_function('name_nested_loud');
