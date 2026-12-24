<?php
// Default values and arguments given by name (epic 19, story 1) of
// functions declared only in some runs (story 6): one name whose bodies
// have other parameters, other default values and other counts.

const BASE_SIZE = 4;

// The common polyfill, with default values, called above its place in
// the file too.
function call_early() { return join_parts(second_part: 'early', first_part: 'called'); }
if (!function_exists('join_parts')) {
    function join_parts($first_part = 'none', $second_part = BASE_SIZE * 2, $part_mark = '-') {
        return $first_part . $part_mark . $second_part . ' ' . func_num_args();
    }
}
if (!function_exists('join_parts')) {
    function join_parts($never_first, $never_second = 'never') { return 'never'; }
}
echo call_early(), ' ', join_parts(), ' ', join_parts('one'), ' ', JOIN_Parts('one', part_mark: '+'), ' ',
    join_parts(part_mark: ' ', second_part: 'x'), "\n";

// One name, three bodies: which one runs is known only when it runs.
for ($chosen_case = 1; $chosen_case <= 3; $chosen_case++) {
    $case_name = 'describe_' . $chosen_case;
    declare_case($chosen_case);
    echo $case_name('a'), ' ', $case_name('a', last_value: 'z'), ' ',
        call_user_func($case_name, last_value: 'y', first_value: 'b'), "\n";
}
function declare_case($chosen_case) {
    if ($chosen_case == 1) {
        function describe_1($first_value, $last_value = 'one') { return "1:$first_value$last_value" . func_num_args(); }
    } elseif ($chosen_case == 2) {
        function describe_2($first_value, $middle_value = [1, 2], $last_value = BASE_SIZE) {
            return "2:$first_value$middle_value[1]$last_value" . func_num_args();
        }
    } else {
        function Describe_3($first_value = 'f', $other_value = 'o', $more_value = 'm', $last_value = 'l') {
            return "3:$first_value$other_value$more_value$last_value" . func_num_args();
        }
    }
}
$picked_body = rand(2, 2);
if ($picked_body == 1) {
    function pick_body($size, $name = 'first', $extra = 1) { return "first $size $name $extra"; }
} elseif ($picked_body == 2) {
    function pick_body($name = 'second', $size = BASE_SIZE + 1) { return "second $size $name " . func_num_args(); }
} else {
    function pick_body($other) { return 'third'; }
}
$body_name = 'Pick_Body';
echo pick_body(), '; ', pick_body(size: 9), '; ', pick_body('n', size: 9), '; ', pick_body(size: 1, name: 'm'), "\n";
echo $body_name(), '; ', $body_name(size: 9), '; ', $body_name('n', size: 9), '; ', $body_name(size: 1, name: 'm'), "\n";
echo call_user_func($body_name), '; ', call_user_func($body_name, size: 9), '; ',
    call_user_func('pick_body', 'n', size: 9), '; ', call_user_func('pick_body', size: 1, name: 'm'), "\n";
for ($turn_index = 0; $turn_index < 20; $turn_index++) {
    if (pick_body(size: $turn_index) !== "second $turn_index second 2") { echo 'wrong'; }
    if ($body_name(size: $turn_index, name: $turn_index) !== "second $turn_index $turn_index 2") { echo 'wrong'; }
}

// The values are worked out in the order they are written, for the body
// that runs.
function show_value($shown_value) { echo "<$shown_value>"; return $shown_value; }
echo pick_body(size: show_value(1), name: show_value(2)), ' ', $body_name(size: show_value(3), name: show_value(4)), "\n";

// In included files: the second has the same names with other parameters.
$file_choice = rand(2, 2);
if ($file_choice == 1) {
    include 'conditional_defaults_1.inc';
} else {
    include 'conditional_defaults_2.inc';
}
echo take_file_part(), ' ', take_file_part(wide: 3), ' ', take_file_part(1, tall: 2), "\n";
$file_name = 'take_file_part';
echo $file_name(), ' ', $file_name(wide: 3), ' ', call_user_func($file_name, 1, tall: 2), "\n";
echo take_inner_part(depth: 5), ' ', take_inner_part(), "\n";

// In eval: declared inside an if there, called from here and there.
eval('if (!function_exists("take_eval_part")) {
    function take_eval_part($left = BASE_SIZE, $right = __LINE__) { return "[$left $right]" . func_num_args(); }
    echo take_eval_part(right: "in"), take_eval_part(), "\n";
} else {
    function take_eval_part($never) { return "never"; }
}');
echo take_eval_part(), take_eval_part(right: 7), take_eval_part(right: 7, left: 8), "\n";
$eval_name = 'take_eval_part';
echo $eval_name(), $eval_name(right: 7), call_user_func($eval_name, 1, right: 7), "\n";
eval('echo pick_body(size: 3), " ", $body_name(size: 3), " ", take_file_part(tall: 6), " ", join_parts(part_mark: "/"), "\n";');
eval('function take_whole_part($left, $right = 2) { return $left . $right; } echo take_whole_part(right: 1, left: 0), "\n";');
echo take_whole_part(left: 5), "\n";

// A value with no value of its own is null, not the default value.
$no_value_name = 'join_parts';
echo @$no_value_name(second_part: $missing_variable), "\n";

// A function that declares another with default values, once a call.
function make_counter() {
    function count_from($start_number = 10, $step_size = 1) {
        return $start_number > 12 ? $start_number : count_from(step_size: $step_size, start_number: $start_number + $step_size);
    }
    return count_from(step_size: 2);
}
echo make_counter(), ' ', count_from(), ' ', count_from(1, step_size: 6), "\n";
