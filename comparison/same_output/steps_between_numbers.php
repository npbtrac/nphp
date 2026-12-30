<?php
// Loops of many whole numbers with, between them, the steps that need the
// interpreter for a moment: echo, variables and functions by a worked-out
// name, @, $GLOBALS, short calls and the ctype functions; each also with
// values that leave its short way.
function add_step($left_number, $step_number = 1) {
    return $left_number + $step_number;
}
function sum_down($start_number) {
    return $start_number <= 0 ? 0 : $start_number + sum_down($start_number - 1);
}
function divide_by($left_number, $right_number) {
    return intdiv($left_number, $right_number);
}
function name_value($some_value) {
    return gettype($some_value) . ':' . $some_value;
}
function change_all() {
    $GLOBALS['shared_total'] += 5;
    return 1;
}
set_error_handler(function ($error_level, $error_text, $error_file, $error_line) {
    echo "[$error_level $error_text $error_line]";
    return true;
});
$shared_total = 0;
$alpha_total = 0;
$beta_total = 0;
$text_total = 'x';
$linked_total = 1;
$other_link = &$linked_total;
$long_text = str_repeat('0123456789abcdef', 270);
$printed_items = [7, 'text', 2.5, true, false, null, -9, '', 'é', PHP_INT_MIN];
$name_items = ['alpha_total', 'beta_total', 'linked_total', 'text_total', 'missing_total'];
$function_items = ['add_step', 'sum_down', 'ADD_STEP', 'name_value', 'missing_function', 'change_all'];
$checked_items = ['123', '12a', 'abc', '', ' ', '0', 'XYZ', '1.5'];

function run_numbers($turn_count, $printed_items, $long_text) {
    $first_total = 0;
    $second_total = 1;
    $third_total = 2;
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $printed_value = $printed_items[$turn_index % 10];
        echo $printed_value, ',';
        $left_number = $turn_index * 3 % 17;
        $right_number = $turn_index * 5 % 13 + 1;
        $first_total += $left_number + $right_number;
        $second_total += $left_number - $right_number;
        $third_total = ($third_total * 3 + $left_number) % 1009;
        $first_total += add_step($left_number);
        $second_total += add_step($left_number, $right_number) + sum_down($right_number);
        $variable_name = $turn_index % 3 == 0 ? 'first_total' : 'third_total';
        $second_total += $$variable_name;
        $$variable_name = $$variable_name + $right_number;
        $function_name = $turn_index % 2 == 0 ? 'add_step' : 'sum_down';
        $third_total += $function_name($right_number);
        $$variable_name += $left_number;
        $silent_value = @$missing_value;
        $first_total += ($silent_value === null ? 1 : 0) + $left_number * $right_number;
        $second_total -= $left_number * 2 + $right_number * 3 + $turn_index;
        $third_total = $third_total % 5003 + $left_number;
        if ($turn_index % 40 == 39) {
            echo $long_text;
            echo "\n";
        }
    }
    echo "\n", $first_total, ' ', $second_total, ' ', $third_total, "\n";
}
run_numbers(20, $printed_items, 'short');
run_numbers(400, $printed_items, $long_text);

$first_sum = 0;
$second_sum = 0;
$digit_count = 0;
$letter_count = 0;
for ($turn_index = 0; $turn_index < 240; $turn_index++) {
    echo $turn_index;
    echo ' ';
    $left_number = $turn_index * 7 % 23;
    $right_number = $turn_index * 11 % 19 + 1;
    $first_sum += $left_number + $right_number;
    $second_sum += $left_number * $right_number;
    $first_sum += $left_number % 3 + $right_number % 4;
    $second_sum += $GLOBALS['shared_total'] + $left_number;
    $checked_text = $checked_items[$turn_index % 8];
    if (ctype_digit($checked_text)) {
        $digit_count++;
    }
    if (ctype_alpha($checked_text[0] ?? '')) {
        $letter_count++;
    }
    $variable_name = $name_items[$turn_index % 5];
    $first_sum += $left_number + $right_number + $turn_index;
    if ($turn_index % 5 < 3) {
        $$variable_name += $left_number;
        $second_sum += $$variable_name;
    } elseif ($turn_index > 220) {
        $read_value = $$variable_name;
        echo '<', gettype($read_value), '>';
        $$variable_name = $turn_index;
        unset($$variable_name);
        $text_total = 'x';
    }
    $first_sum += $left_number - $right_number;
    $second_sum += $left_number + 3 * $right_number;
    $function_name = $function_items[$turn_index % 6];
    if (function_exists($function_name)) {
        $found_value = $function_name($left_number);
        echo $found_value;
    } else {
        echo $function_name;
    }
    $second_sum += divide_by($left_number, $turn_index % 9 + 1);
    $silent_value = @$checked_items[$turn_index];
    $first_sum += ($silent_value === null ? 2 : 3) + $left_number;
    $second_sum += $right_number - $left_number;
    if ($turn_index > 230) {
        echo $never_set;
        echo $checked_items;
        $first_sum += add_step($left_number, $never_set) + ctype_digit($left_number);
        echo add_step(PHP_INT_MAX, $right_number);
    }
    echo error_reporting(), "\n";
}
echo "$first_sum $second_sum $digit_count $letter_count $alpha_total $beta_total $linked_total $other_link $shared_total\n";

// A light call that stops in its function, and one that never ends well.
$deep_sum = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $left_number = $turn_index % 7;
    $deep_sum += $left_number + $turn_index;
    $deep_sum += $left_number * 2 + 1;
    $deep_sum += $left_number * 3 + 2;
    $deep_sum += $left_number * 4 + 3;
    $deep_sum += $left_number * 5 + 4;
    $deep_sum += $left_number * 6 + 5;
    $deep_sum += add_step($turn_index == 50 ? PHP_INT_MAX : 1);
    $deep_sum += add_step($turn_index % 20 == 3 ? '12' : 4, 2.5);
    echo $deep_sum;
    echo "\n";
    $function_name = $turn_index > 30 ? 'sum_down' : 'add_step';
    $deep_sum += $function_name($turn_index);
    $deep_sum += $left_number * 7 + 6;
    $deep_sum -= $left_number * 8 + 7;
}
restore_error_handler();
$plain_total = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $plain_total += $turn_index * 2 + 1;
    $plain_total += $turn_index * 3 + 2;
    $plain_total += $turn_index * 4 + 3;
    $plain_total += $turn_index * 5 + 4;
    $plain_total += $turn_index * 6 + 5;
    $plain_total += $turn_index * 7 + 6;
    echo $plain_total, ' ';
    if ($turn_index > 27) {
        echo $not_there, "\n";
        ctype_digit($turn_index);
        $function_name = 'missing_function';
        $plain_total += $turn_index > 28 ? $function_name($turn_index) : 1;
    }
}
