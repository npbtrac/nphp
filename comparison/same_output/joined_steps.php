<?php
// The steps interpreter mode joins in the code of functions copied in
// place: a value's `%` then the copy a function takes and its own `%`
// with a jump, two values copied, a constant read just before the
// arithmetic that uses it, and a `++` just before the end of a loop.
// `$sum = $sum + rand(...)` is one step too. A call by name of a
// function of the script takes the way of a direct
// call. Each with the values its fast way takes, and with every other
// kind, which must give what PHP gives, warnings and errors included.
function check_even($loop_value) {
    return $loop_value % 2 == 0;
}
function add_scaled($float_total, $loop_value) {
    $scaled_value = $loop_value / SCALE_DIVISOR;
    return $float_total + $scaled_value;
}
function add_scaled_float($float_total, $loop_value) {
    $scaled_value = $loop_value / FLOAT_DIVISOR;
    return $float_total + $scaled_value;
}
function add_scaled_text($float_total, $loop_value) {
    $scaled_value = $loop_value * TEXT_FACTOR;
    return $float_total + $scaled_value;
}
function add_scaled_three($float_total, $loop_value) {
    $scaled_value = $loop_value / THREE_DIVISOR;
    return $float_total + $scaled_value;
}
define('SCALE_' . 'DIVISOR', 8);
define('FLOAT_' . 'DIVISOR', 2.5);
define('TEXT_' . 'FACTOR', '3');
define('THREE_' . 'DIVISOR', 3);
$even_count = 0;
$float_total = 0.5;
for ($loop_index = 0; $loop_index < 40; $loop_index++) {
    $loop_value = $loop_index % 10;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value);
        $even_count++;
    }
}
echo $even_count, ' ', $float_total, "\n";
// Other divisors and types for the constant.
$total_value = 0.5;
for ($loop_index = 0; $loop_index < 12; $loop_index++) {
    $total_value = add_scaled_float($total_value, $loop_index);
    $total_value = add_scaled_text($total_value, $loop_index);
    $total_value = add_scaled_three($total_value, $loop_index);
    $total_value = add_scaled($total_value, -$loop_index);
}
echo $total_value, "\n";
// Values that aren't whole numbers.
$float_count = 0;
$float_total = 0.5;
for ($loop_index = 0; $loop_index < 6; $loop_index++) {
    $loop_value = ($loop_index + 0.5) % 10;
    if (check_even($loop_value)) {
        $float_total = add_scaled($float_total, $loop_value + 0.25);
        $float_count++;
    }
}
echo $float_count, ' ', $float_total, "\n";
$text_count = 0;
$text_total = '1.5';
for ($loop_index = 0; $loop_index < 6; $loop_index++) {
    $loop_value = '7' % 10;
    if (check_even($loop_value)) {
        $text_count++;
    }
    $text_total = add_scaled($text_total, '12');
    $text_count++;
}
echo $text_count, ' ', $text_total, "\n";
// A variable that has no value, in each place.
$step_count = null;
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    $null_total = add_scaled($missing_total, $loop_index);
    $null_total = add_scaled(1.5, $missing_value);
    $step_count++;
}
echo $null_total, ' ', $step_count, "\n";
$text_step = 'a';
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    $text_step++;
}
echo $text_step, "\n";
$float_step = 1.5;
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    $float_step++;
}
echo $float_step, "\n";
$large_step = 9223372036854775806;
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    $large_step++;
}
echo $large_step, "\n";
$large_value = 9223372036854775807;
if (check_even($large_value % 7)) {
    echo "even\n";
} else {
    echo "odd\n";
}
$negative_value = -15;
if (check_even($negative_value % 4)) {
    echo "even\n";
} else {
    echo "odd\n";
}
echo add_scaled(0.5, -9223372036854775807 - 1), "\n";
echo add_scaled(0.5, 1099511627776), "\n";
$random_sum = 0;
$random_float = 0.5;
$random_text = '3';
$random_large = 9223372036854775806;
for ($loop_index = 0; $loop_index < 4; $loop_index++) {
    $random_sum = $random_sum + rand(5, 5);
    $random_float = $random_float + rand(2, 2);
    $random_text = $random_text + rand(1, 1);
    $random_large = $random_large + rand(1, 1);
    $random_unset = $random_unset + rand(7, 7);
}
echo $random_sum, ' ', $random_float, ' ', $random_text, ' ', $random_large, ' ', $random_unset, "\n";
function pair_label($first_value, $second_value) {
    return $first_value . '-' . $second_value;
}
$pair_name = 'pair_label';
for ($loop_index = 0; $loop_index < 3; $loop_index++) {
    echo $pair_name($loop_index, $loop_index * 2), ' ', $pair_name($loop_index, $missing_pair), "\n";
}
echo $pair_name('a', 'b', 'c'), "\n";
echo $pair_name('f'), "\n";
