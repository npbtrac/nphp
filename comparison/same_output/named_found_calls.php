<?php
// Values given by name to functions found by their names: one place that
// calls several functions, whose parameters are in other orders, functions
// with defaults left out, and calls whose values need more than the few
// steps a small function takes in nphp.

function add_step($some_number, $step_number = 3) {
    return $some_number + $step_number;
}
function take_step($step_number, $some_number = 100) {
    return $some_number - $step_number;
}
function count_given($some_number = 1, $step_number = 2, $third_number = 3) {
    return func_num_args() * 1000 + $some_number + $step_number + $third_number;
}
function pick_plain($some_number = 2.5, $step_number = null, $third_number = true) {
    return $some_number;
}
function type_values(int $some_number, float $step_number = 1.5): float {
    return $some_number + $step_number;
}
function walk_down($some_number, $step_number = 1) {
    if ($some_number <= 0) {
        return $step_number;
    }
    return walk_down($some_number - 1, step_number: $step_number + 1);
}
function join_values($some_number, $step_number = 'none') {
    return $some_number . '/' . $step_number;
}
function add_many($n1, $n2 = 2, $n3 = 3, $n4 = 4, $n5 = 5, $n6 = 6, $n7 = 7, $n8 = 8, $n9 = 9, $step_number = 10, $some_number = 0) {
    return $n1 + $n2 + $n3 + $n4 + $n5 + $n6 + $n7 + $n8 + $n9 + $step_number + $some_number;
}
function show_error($error_level, $error_message) {
    echo '[', $error_level, ' ', $error_message, "]\n";
    return true;
}
set_error_handler('show_error');

$called_names = ['add_step', 'take_step', 'count_given', 'pick_plain', 'type_values', 'walk_down', 'join_values', 'ADD_STEP'];
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $called_name = $called_names[$turn_index % 8];
    echo $called_name, ' ', $called_name(step_number: $turn_index, some_number: 5);
    echo ' ', call_user_func($called_name, step_number: 7, some_number: $turn_index);
    echo ' ', $called_name === 'take_step' ? '' : call_user_func($called_name, $turn_index % 5, step_number: 3), "\n";
    if ($turn_index === 20) {
        // The place calls another function from now on.
        $called_names[0] = 'count_given';
    }
}
// One name only, the others by default; the first value with no name.
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $called_name = $turn_index % 2 ? 'add_step' : 'count_given';
    echo $called_name(some_number: $turn_index), ' ';
    echo call_user_func($called_name, some_number: $turn_index), ' ';
    echo call_user_func('count_given', $turn_index), ' ', call_user_func('count_given'), "\n";
}
echo call_user_func('add_many', 1, step_number: 20), ' ', call_user_func('add_many', 1, some_number: 4, n3: 0), "\n";
// Values a small function's few steps don't have: the usual ones go on.
$given_values = [PHP_INT_MAX, 1.5, '12', '7 apples', true, null, -4];
for ($turn_index = 0; $turn_index < 7; $turn_index++) {
    $given_value = $given_values[$turn_index];
    echo call_user_func('add_step', step_number: 2, some_number: $given_value), ' ';
    echo call_user_func('add_step', step_number: $given_value, some_number: 1), "\n";
}
// PHP's error shows call_user_func's own frame.
function fail_inside($some_number, $step_number = 4) {
    return $some_number % ($step_number - 4);
}
$called_name = 'fail_inside';
echo $called_name(some_number: 3, step_number: 6), "\n";
echo call_user_func('fail_inside', some_number: 8);
