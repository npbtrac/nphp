<?php
// The last `if` of a loop of whole numbers, whose `if` and `else` are each
// one small step (a copy, or an addition), when other values come in the
// middle of the loop (improvement 14.3): a float in the compared variable
// or in the copied one, a sum past the largest whole number, a string.
// The loop goes on in its usual way, with PHP's answers.

$largest_value = 0;
$even_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $turn_count = $turn_count + 1;
    if ($turn_index == 6) {
        $largest_value = 2.5;
    }
    if ($turn_index > $largest_value) {
        $largest_value = $turn_index;
    } else {
        $even_total += 2;
    }
}
echo $largest_value, ' ', $even_total, ' ', $turn_count, "\n";

// The addition of the `else` goes past the largest whole number.
$step_total = PHP_INT_MAX - 3;
$copied_value = 0;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    if ($turn_index == 99) {
        $copied_value = $turn_index;
    } else {
        $step_total += 2;
    }
}
echo $step_total, ' ', $copied_value, "\n";

// The copied variable holds a float, then a string.
$source_value = 1;
$kept_value = 0;
$skip_count = 0;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    if ($turn_index == 3) {
        $source_value = 4.5;
    }
    if ($turn_index == 6) {
        $source_value = '7 apples';
    }
    if ($turn_index % 2 == 0) {
        $kept_value = $source_value;
    } else {
        $skip_count++;
    }
}
echo $kept_value, ' ', $skip_count, "\n";

// The limit compared with is a string for a few turns.
$turn_limit = 4;
$under_count = 0;
$over_count = 0;
for ($turn_index = 0; $turn_index < 10; $turn_index++) {
    if ($turn_index == 5) {
        $turn_limit = '6';
    }
    if ($turn_index == 8) {
        $turn_limit = 7;
    }
    if ($turn_index < $turn_limit) {
        $under_count++;
    } else {
        $over_count += 3;
    }
}
echo $under_count, ' ', $over_count, "\n";
