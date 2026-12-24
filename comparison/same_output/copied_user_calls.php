<?php
// call_user_func with values by name, whose function the script names: its
// body is copied into its caller, and a stack trace still shows both calls
// (epic 19): nphp must print exactly what PHP 8.5.13 prints, in both modes.
function show_warning($error_level, $error_message, $error_file, $error_line) {
    echo "[$error_message $error_line]\n";
    return true;
}
function show_trace($error_level, $error_message, $error_file, $error_line) {
    throw_inside($error_message);
}
function throw_inside($message_text) {
    return $message_text % 0;
}
function add_step($some_number, $step_number = 3) {
    return $some_number + $step_number;
}
function Count_Values($first_value = 1, $second_value = 2, $third_value = 3) {
    return func_num_args() . $first_value . $second_value . $third_value;
}
function change_value($some_number, $step_number = 2) {
    $some_number = $some_number * $step_number;
    return $some_number % ($step_number - 4);
}
function fill_list($some_value, $number_list = [1, 2]) {
    $number_list[] = $some_value;
    return $some_value . count($number_list);
}
function choose_side($is_left, $side_size = 1) {
    if ($is_left) {
        return 'left' . $side_size;
    }
    return 10 % $side_size;
}
function print_order($order_text) {
    echo $order_text, ' ';
    return $order_text;
}
$given_values = [PHP_INT_MAX, 1.5, '12', true, null, -4];
$given_total = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $given_value = $given_values[$turn_index];
    echo call_user_func('add_step', step_number: 2, some_number: $given_value), ' ';
    echo call_user_func('ADD_Step', $given_value, step_number: 1), ' ';
    echo call_user_func('\add_step', some_number: 1), ' ';
    echo call_user_func('count_values', second_value: $given_value), ' ';
    echo call_user_func('count_values', $given_value, third_value: 5), ' ';
    echo call_user_func('change_value', some_number: 7), ' ';
    echo call_user_func('fill_list', some_value: $given_value), ' ';
    echo call_user_func('choose_side', side_size: 3, is_left: $turn_index % 2), "\n";
    $given_total += call_user_func('add_step', step_number: $turn_index, some_number: 1);
}
echo $given_total, "\n";
echo call_user_func('add_step', step_number: print_order(1), some_number: print_order(2)), "\n";
set_error_handler('show_warning');
echo call_user_func('add_step', step_number: $missing_number, some_number: '3 apples'), "\n";
restore_error_handler();
$kept_number = 5;
echo call_user_func('add_step', some_number: $kept_number, step_number: $kept_number = 8), "\n";
try_side(3);
function try_side($side_size) {
    // The names and the values as the call gives them.
    if ($side_size > 0) {
        return try_side($side_size - 1) + call_user_func('add_step', step_number: 1, some_number: 2);
    }
    echo call_user_func('choose_side', side_size: $side_size, is_left: false);
}
