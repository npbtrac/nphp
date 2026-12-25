<?php
// One part of script-epic-18.php alone, in 1,000,000 turns. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$rest_total = 0;
$rest_check = 0;
$call_total = 0;
$call_check = 0;
$given_total = 0;
$given_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // A function that takes any number of values.
    $first_number = rand(1, 1000);
    $second_number = rand(1, 1000);
    $rest_total += add_rest($first_number, $second_number, 3);
    $rest_check += $first_number + $second_number + 5;

    // The values of a call from an array.
    $number_pair = [$first_number, $second_number];
    $call_total += subtract_pair(...$number_pair);
    $call_total += subtract_pair($first_number, ...[$second_number]);
    $call_total += call_user_func_array('subtract_pair', $number_pair);
    $call_check += 3 * ($first_number - $second_number);

    // All the values of a call.
    $given_total += count_given($first_number, $second_number);
    $given_check += $second_number + 2;
}

function add_rest($start_number, ...$rest_items)
{
    return $start_number + $rest_items[0] + $rest_items[1] + count($rest_items);
}

function subtract_pair($left_number, $right_number)
{
    return $left_number - $right_number;
}

function count_given($first_value)
{
    $given_items = func_get_args();
    return $given_items[1] + count($given_items);
}
echo $rest_total, ' ', $rest_check, "\n";
echo $call_total, ' ', $call_check, "\n";
echo $given_total, ' ', $given_check, "\n";
