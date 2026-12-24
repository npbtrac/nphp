<?php
// A count that goes up or down when a condition holds
// (`if ($list) { $count++; }`), which a loop takes in one step with no
// jump (improvement 18.2's twelfth round): conditions of every type,
// counts that are no whole numbers, and a count at the largest whole
// number. The same output as PHP 8.5.13 in both modes.

const GIVEN_LISTS = [[], [7], [7, 'eight' => 8]];

// Arrays, booleans and whole numbers as the condition.
$list_count = 0;
$flag_count = 0;
$down_count = 100;
$number_count = 0;
$wide_count = 0;
$less_count = 0;
$else_count = 0;
$other_count = 0;
$not_count = 0;
for ($turn_index = 0; $turn_index < 60; $turn_index++) {
    $given_list = GIVEN_LISTS[$turn_index % 3];
    if ($given_list) { $list_count++; }
    $given_flag = $turn_index % 4 === 1;
    if ($given_flag) { $flag_count++; }
    if ($given_flag) { $down_count--; }
    $given_number = $turn_index % 5 - 2;
    if ($given_number) { $number_count++; }
    if ($given_number) { $wide_count += 3; }
    if ($given_number) { $less_count -= 7; }
    if ($given_list) { $else_count++; } else { $other_count++; }
    if (!$given_list) { $not_count++; }
}
echo $list_count, ' ', $flag_count, ' ', $down_count, ' ', $number_count, ' ', $wide_count, ' ', $less_count, "\n";
echo $else_count, ' ', $other_count, ' ', $not_count, ' ', $turn_index, "\n";

// Strings, numbers with a point and null as the condition.
$text_count = 0;
$zero_count = 0;
$float_count = 0;
$null_count = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $given_text = $turn_index % 2 === 0 ? 'yes' : '';
    if ($given_text) { $text_count++; }
    $zero_text = $turn_index % 3 === 0 ? '0' : '00';
    if ($zero_text) { $zero_count++; }
    $given_float = $turn_index % 4 === 0 ? 0.0 : 1.5;
    if ($given_float) { $float_count++; }
    $given_null = $turn_index % 5 === 0 ? null : $turn_index;
    if ($given_null) { $null_count++; }
}
echo $text_count, ' ', $zero_count, ' ', $float_count, ' ', $null_count, "\n";

// A count that is no whole number, and one that becomes none.
$point_count = 0.5;
$empty_count = null;
$digit_count = '5';
$large_count = PHP_INT_MAX - 3;
$small_count = PHP_INT_MIN + 3;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $given_flag = $turn_index % 2 === 0;
    if ($given_flag) { $point_count++; }
    if ($given_flag) { $empty_count++; }
    if ($given_flag) { $digit_count++; }
    if ($given_flag) { $large_count++; }
    if ($given_flag) { $small_count--; }
    if ($turn_index % 4 === 3) {
        echo $point_count, ' ', $empty_count, ' ', $digit_count, ' ', $large_count, ' ', $small_count, "\n";
    }
}

// The count is the condition, and the condition changes in the loop.
$same_count = 1;
$late_count = 0;
$turned_flag = false;
$turned_count = 0;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    if ($same_count) { $same_count++; }
    if ($late_count) { $late_count++; }
    if ($turn_index === 4) {
        $late_count = 10;
        $turned_flag = true;
    }
    if ($turned_flag) { $turned_count++; }
}
echo $same_count, ' ', $late_count, ' ', $turned_count, "\n";

// In a function, with a list that is given.
function count_filled($given_items, $turn_count)
{
    $filled_count = 0;
    for ($turn_index = 0; $turn_index < $turn_count; $turn_index++) {
        $given_list = $given_items[$turn_index % count($given_items)];
        if ($given_list) { $filled_count++; }
    }
    return $filled_count;
}
echo count_filled(GIVEN_LISTS, 31), ' ', count_filled([[], []], 9), ' ', count_filled([[1]], 9), "\n";
