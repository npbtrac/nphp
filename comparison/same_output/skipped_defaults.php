<?php

// Calls that leave out parameters before their last value: PHP works out
// the default values of those first, in order, and only then checks the
// types, of values given and left out alike. Parameters after the last
// value each get theirs just before their own check.

const WHOLE_NUMBER = 4;
const NUMBER_TEXT = '5';
const HALF_NUMBER = 2.5;
const APPLE_TEXT = '5 apples';
const NUMBER_LIST = [1, 2];

function print_message($error_level, $error_message, $error_file, $error_line)
{
    echo '[', $error_level, ' ', $error_message, ' ', $error_line, ']';
    return true;
}
set_error_handler('print_message');

function join_checked(
    int $first_number = 1,
    int $second_number = NUMBER_TEXT,
    string $third_text = APPLE_TEXT * 2,
    int $fourth_number = HALF_NUMBER,
    $last_value = APPLE_TEXT + 1
) {
    return func_num_args() . ':' . $first_number . ',' . $second_number . ',' . $third_text
        . ',' . $fourth_number . ',' . $last_value . ($second_number === 5) . "\n";
}

function count_small(int $first_number = 1, $second_value = WHOLE_NUMBER * 2, $last_value = 0)
{
    return $first_number + $second_value + $last_value;
}

function read_small(int $first_number = 1, float $second_number = 3, $last_value = 0)
{
    return $second_number / 2 + $first_number + $last_value;
}

function fill_items(?int $first_number = null, array $number_items = NUMBER_LIST, $last_value = 7)
{
    $number_items[] = $first_number;
    $number_items[] = $last_value;
    return count($number_items) . $number_items[0] . $number_items[3];
}

// Called with no error, from code that arrives while it runs.
$eval_text = 'return join_checked(fourth_number: 6, first_number: 2.5);';
$own_name = 'join_checked';
$small_name = 'count_small';
for ($run_index = 0; $run_index < 3; $run_index++) {
    echo join_checked(last_value: $run_index, first_number: '3');
    echo join_checked(fourth_number: '8', first_number: 3.5);
    echo join_checked(third_text: 9);
    echo join_checked(1.5);
    echo $own_name(last_value: $run_index, first_number: 3.5);
    echo $own_name(2, fourth_number: 3.5);
    echo call_user_func('join_checked', third_text: $run_index, first_number: '7');
    echo eval($eval_text);
    echo count_small(last_value: 2, first_number: 1.5), ' ', $small_name(last_value: '3'), ' ';
    echo read_small(last_value: $run_index), ' ', read_small('5', last_value: 1), ' ';
    echo fill_items(last_value: $run_index), ' ', fill_items(1.5, last_value: 'z'), "\n";
}

// A handler that fails for the second of two defaults that warn: the
// value of the wrong type is never looked at.
function stop_message($error_level, $error_message, $error_file, $error_line)
{
    echo $error_message, "\n";
    if (defined('WARNED_ONCE')) {
        return 1 % 0;
    }
    return define('WARNED_ONCE', true);
}
function stop_checked(
    int $first_number,
    $second_value = APPLE_TEXT * 3,
    $third_value = APPLE_TEXT * 4,
    $last_value = 1
) {
    return $first_number;
}
set_error_handler('stop_message');
$stop_name = 'stop_checked';
echo $stop_name(last_value: 3, first_number: 'word');
