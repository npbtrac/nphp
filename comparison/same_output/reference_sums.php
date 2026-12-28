<?php
// Sums of variables that are references, and elements taken by a key
// worked out in the call: interpreter mode does several of the steps at
// once for whole numbers, and each step alone for anything else.
$pair_list = [3, 4];
$total_number = 0;
$other_total = 0;
$plain_sum = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    $first_item = &$pair_list[$turn_index % 2];
    $second_item = &pick_item($pair_list, 1 - $turn_index % 2);
    $first_item += $turn_index;
    $second_item -= 1;
    $total_number += $first_item + $second_item;
    $other_total += $first_item - $second_item;
    $other_total += $first_item * $second_item;
    $plain_sum = $first_item + $second_item;
    echo $total_number, ' ', $other_total, ' ', $plain_sum, "\n";
}

// The total is a float, a string, null or not there, or gets too large.
$total_items = [1.5, '7', null, true, PHP_INT_MAX, PHP_INT_MAX - 6, '1.5'];
for ($turn_index = 0; $turn_index < 7; $turn_index++) {
    $kind_total = $total_items[$turn_index];
    $kind_total += $first_item + $second_item;
    echo $kind_total, "\n";
}
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $missing_total += $first_item + $second_item;
}
echo $missing_total, "\n";

// The references hold other values than whole numbers.
$value_items = [1, 2.5, '3', PHP_INT_MAX, null, false, '4.5'];
$value_total = 0;
for ($turn_index = 0; $turn_index < 7; $turn_index++) {
    $left_value = &$value_items[$turn_index];
    for ($other_index = 0; $other_index < 7; $other_index++) {
        $right_value = &pick_item($value_items, 6 - $other_index);
        $value_total = 0;
        $value_total += $left_value + $right_value;
        echo $value_total, ' ';
        $value_total += $left_value - $right_value;
        echo $value_total, ' ';
    }
    echo "\n";
}

// The total is one of the two, or a reference itself.
$left_value = &$pair_list[0];
$right_value = &$pair_list[1];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $left_value += $left_value + $right_value;
    $right_value = $left_value - $right_value;
    $shared_total = &$left_value;
    $shared_total += $left_value + $right_value;
    echo $pair_list[0], ' ', $pair_list[1], ' ', $shared_total, "\n";
}

// Keys worked out that are no whole numbers, or not there yet.
$grown_list = [1, 2];
foreach ([0, '1', 2, 'name', 1.0, true] as $given_key) {
    $taken_item = &pick_item($grown_list, $given_key);
    $taken_item .= 'x';
    $taken_item = &take_next($grown_list, 5);
    $taken_item = 6;
}
unset($taken_item);
foreach ($grown_list as $list_key => $list_value) {
    echo $list_key, '=', $list_value, ' ';
}
echo "\n";

function &pick_item(&$some_list, $item_place)
{
    return $some_list[$item_place];
}

function &take_next(&$some_list, $item_place)
{
    return $some_list[$item_place + 1];
}
