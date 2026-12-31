<?php
// Calls by a worked-out name with more values than the function has
// parameters: the ones past them are dropped, whatever they are, and a
// function that asks for them still finds them.
function add_one($left_number) { return $left_number + 1; }
function take_none() { return 7; }
function pick_sign($left_number, $right_number) { return $left_number > $right_number ? 1 : -1; }
function count_given($first_value) { return func_num_args() * 100 + $first_value; }
function with_default($first_value, $second_value = 5) { return $first_value * $second_value; }
function sum_deep($start_number) { return $start_number <= 0 ? 0 : $start_number + sum_deep($start_number - 1); }
function make_text($some_value) { return "<$some_value>"; }
$function_items = ['add_one', 'take_none', 'pick_sign', 'count_given', 'with_default', 'sum_deep', 'make_text'];
$number_total = 0;
$text_list = 'a list';
$value_items = [1, 2];
for ($turn_index = 0; $turn_index < 140; $turn_index++) {
    $function_name = $function_items[$turn_index % 7];
    $left_number = $turn_index % 11;
    $right_number = $turn_index % 5;
    $number_total += (int) $function_name($left_number, $right_number, 3, 4);
    $number_total += (int) $function_name($left_number, $right_number, $text_list);
    $number_total += (int) $function_name($left_number, $right_number, $value_items, null, 2.5);
    echo $function_name($left_number, $right_number, $text_list . $turn_index), ' ';
    if ($turn_index % 7 != 2) {
        echo $function_name($left_number), ' ', $function_name(2.5, true), ' ';
    }
    $number_total += $left_number * 2 + $right_number;
    $number_total += $left_number * 3 - $right_number;
}
echo "\n$number_total $text_list ", count($value_items), "\n";
