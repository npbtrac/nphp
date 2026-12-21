<?php
// Whole numbers whose sum, difference or product passes 64 bits, and
// floats written in the script with `+`, `-`, `*` and `/` (improvement
// 13.3): with whole numbers and floats each takes a shorter way, and
// every other value the rules, in a loop and out of it.

function pick_side_value($pick_index)
{
    if ($pick_index == 0) { return 7; }
    if ($pick_index == 1) { return -7; }
    if ($pick_index == 2) { return 2.5; }
    if ($pick_index == 3) { return -0.0; }
    if ($pick_index == 4) { return '3'; }
    if ($pick_index == 5) { return '1.5'; }
    if ($pick_index == 6) { return null; }
    if ($pick_index == 7) { return true; }
    if ($pick_index == 8) { return false; }
    if ($pick_index == 9) { return PHP_INT_MAX; }
    if ($pick_index == 10) { return PHP_INT_MIN; }
    if ($pick_index == 11) { return 0; }
    return 1e308;
}

$largest_number = PHP_INT_MAX;
$smallest_number = PHP_INT_MIN;
for ($turn_index = 1; $turn_index <= 4; $turn_index++) {
    $sum_value = 9223372036854775807 + $turn_index;
    $turned_sum = $turn_index + $largest_number;
    $difference_value = $smallest_number - $turn_index;
    $minus_difference = -9223372036854775807 - $turn_index - 5;
    $product_value = $largest_number * $turn_index;
    $minus_product = $largest_number * -$turn_index;
    $smallest_product = $smallest_number * $turn_index;
    $slot_sum = $largest_number + $largest_number;
    $back_again = $largest_number + $turn_index - $turn_index;
    echo $sum_value, ' ', $turned_sum, ' ', $difference_value, ' ', $minus_difference, "\n";
    echo $product_value, ' ', $minus_product, ' ', $smallest_product, ' ', $slot_sum, ' ', $back_again, "\n";
}
echo 3000000000 * 4000000000, ' ', $largest_number + 1, ' ', $smallest_number - 1, "\n";

for ($pick_index = 0; $pick_index <= 12; $pick_index++) {
    $side_value = pick_side_value($pick_index);
    $added_value = $side_value + 0.25;
    $turned_added = 0.25 + $side_value;
    $subtracted_value = $side_value - 1.5;
    $turned_subtracted = 1.5 - $side_value;
    $multiplied_value = $side_value * 2.0;
    $turned_multiplied = -2.0 * $side_value;
    $divided_value = $side_value / 0.5;
    $quarter_value = $side_value * 0.25 + 0.5 - 0.125;
    echo $pick_index, ': ', $added_value, ' ', $turned_added, ' ', $subtracted_value, ' ',
        $turned_subtracted, ' ', $multiplied_value, ' ', $turned_multiplied, ' ', $divided_value,
        ' ', $quarter_value, "\n";
    // Whole numbers and floats only.
    if ($pick_index <= 3 || $pick_index >= 9) {
        $stepped_value = $side_value;
        $stepped_value++;
        $stepped_value--;
        $stepped_value--;
        echo '  ', $stepped_value, "\n";
    }
}

// A float that becomes a string between two turns, and back.
$changing_value = 1.5;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $changed_value = $changing_value * 3.0 - 0.5;
    echo $changed_value, "\n";
    $changing_value = $turn_index % 2 == 0 ? '4' : 2.25;
}

// Two steps of floats in a row (`$x + 1.5 - 1`, `$a - $b - 0.25`), and
// `rand()` added to a float, with every kind of value on the left.
for ($pick_index = 0; $pick_index <= 12; $pick_index++) {
    $side_value = pick_side_value($pick_index);
    $other_value = pick_side_value(12 - $pick_index);
    $twice_value = $side_value + 1.5 - 1;
    $turned_twice = 2.5 - $side_value * 0.5;
    $divided_twice = $side_value * 2.0 / 4;
    $slots_value = $side_value - $other_value - 0.25;
    $slots_product = $side_value * $other_value + 0.5;
    $slots_sum = $side_value + $other_value * 1.0;
    $random_sum = $side_value + 0.5 + rand(0, 0);
    echo $pick_index, ': ', $twice_value, ' ', $turned_twice, ' ', $divided_twice, ' ',
        $slots_value, ' ', $slots_product, ' ', $slots_sum, ' ', $random_sum, "\n";
}
$whole_left = 9007199254740993;
$whole_right = 3;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    echo $whole_left - $whole_right - 0.25, ' ', $whole_left * $whole_right + 0.5, "\n";
    $whole_right = 3.0;
}
