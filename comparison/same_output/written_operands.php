<?php
// `$a = $a + $b` and its kin, where the variable written is one of the
// two read: it keeps its type while both are whole numbers, and takes
// PHP's other answers (a float past 64 bits, a string's number, true as
// 1) when they are not, letting go of the string it held.
$sum_value = 0;
$step_value = 3;
$mark_text = '';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $sum_value = $sum_value + $step_value;
    $step_value = $turn_index - $step_value;
    $sum_value = $step_value * $sum_value;
    $sum_value = 7 + $sum_value;
    $mark_text .= $sum_value . ' ';
    if ($turn_index == 5) {
        // A string of digits, made here: used once, then let go of.
        $sum_value = '1' . $turn_index;
    }
    if ($turn_index == 8) {
        $step_value = $turn_index > 3;
    }
    if ($turn_index == 10) {
        $step_value = 2.5;
    }
}
echo $mark_text, "\n";
$wide_value = 9223372036854775800;
$wide_step = 5;
$wide_value = $wide_value + $wide_step;
echo $wide_value, ' ';
$wide_value = $wide_value + $wide_step;
echo $wide_value, ' ';
$wide_step = $wide_step - $wide_value;
echo $wide_step, "\n";
function add_twice($first_value, $second_value) {
    $first_value = $first_value + $second_value;
    $second_value = $first_value - $second_value;
    $first_value = $second_value + $first_value;
    return $first_value . '/' . $second_value;
}
echo add_twice(1, 2), ' ', add_twice('4', 5), ' ', add_twice(1.5, 2), ' ', add_twice(true, 9), ' ', add_twice('x' . 'y' === 'xy', '12'), "\n";
