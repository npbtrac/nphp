<?php
// What compiled code works out itself since epic 17: `**`, `~`, casts of
// whole numbers, comparisons of floats, a character of a string and joins
// with short numbers; and the values each of them hands to the runtime.
function name_number_type($checked_number)
{
    return $checked_number === @(int) $checked_number ? 'int' : 'float';
}

function show_powers($base_number, $power_number)
{
    echo $base_number, ' ** ', $power_number, ': ', $base_number ** $power_number, ' ';
    echo name_number_type($base_number ** $power_number), ' ', ~$base_number, ' ';
    echo $base_number ** 1, ' ', $base_number ** 2, ' ', $base_number ** 3, ' ';
    echo $base_number ** 4, ' ', $base_number ** 0, ' ', 2 ** $power_number, ' ';
    echo (-2) ** $power_number, "\n";
}

for ($base_number = -5; $base_number < 12; $base_number++) {
    for ($power_number = -2; $power_number < 70; $power_number += 7) {
        // 0 to a power below 0 has a message of its own.
        if ($base_number != 0 || $power_number >= 0) { show_powers($base_number, $power_number); }
    }
}
show_powers(3037000499, 2);
show_powers(3037000500, 2);
show_powers(-9223372036854775807 - 1, 1);
show_powers(2, 62);
show_powers(2, 63);
show_powers(-2, 63);
show_powers(1, 9223372036854775807);
show_powers(0, 9223372036854775807);
show_powers(-1, 9223372036854775807);
show_powers('3', '4');

// Casts of strings that start with a number, or don't.
$number_text = '12 pieces';
echo (int) $number_text, ' ', (int) '1e3x', ' ', (int) '', ' ', (int) 'abc', ' ';
echo (int) '-5x', ' ', (int) '123456789012345678901', ' ', (int) '0x1A', ' ';
echo (int) '1.9', ' ', (int) ' 7', ' ', (int) '999999999999999999', ' ';
echo (int) '9999999999999999999', "\n";
for ($whole_number = -3; $whole_number < 20000; $whole_number += 777) {
    $whole_text = (string) $whole_number;
    $read_number = (int) $whole_text + 1;
    $float_number = (float) $whole_number;
    $is_other = (bool) $whole_number;
    $mixed_sum = $float_number + (bool) $whole_number;
    $mixed_product = $float_number * (bool) ($whole_number % 2) - (bool) $float_number;
    $ending_text = $whole_number . ' pieces';
    $starting_text = $whole_text . $whole_number;
    echo $whole_text, ' ', $read_number, ' ', $float_number, ' ', $is_other, ' ', $mixed_sum;
    echo ' ', $mixed_product, ' ', (int) $ending_text, ' ', $ending_text, ' ', $starting_text, "\n";
}

// Floats, whole numbers, booleans and NAN on each side of a comparison.
function compare_both_ways($left_value, $right_value)
{
    if ($left_value < $right_value) { echo '<'; }
    if ($left_value <= $right_value) { echo '<='; }
    if ($left_value > $right_value) { echo '>'; }
    if ($left_value >= $right_value) { echo '>='; }
    if (!($left_value < $right_value)) { echo '!<'; }
    if (!($left_value >= $right_value)) { echo '!>='; }
    if ($left_value == $right_value) { echo '=='; }
    if ($left_value >= 0 && $left_value < 1) { echo ' part'; }
    echo ' ';
}
$not_number = 1e999 - 1e999;
compare_both_ways(1.5, 2);
compare_both_ways(2, 1.5);
compare_both_ways(2.0, 2);
compare_both_ways(-0.0, 0);
compare_both_ways(0.25, 0.5);
compare_both_ways($not_number, 1);
compare_both_ways(1, $not_number);
compare_both_ways($not_number, $not_number);
compare_both_ways(1e999, 9223372036854775807);
compare_both_ways(9223372036854775807, 9223372036854775807.0);
compare_both_ways(true, 5);
compare_both_ways(0.5, true);
compare_both_ways('1.5', 1.5);
compare_both_ways(null, 0.5);
compare_both_ways('b', 0.5);
echo "\n";
for ($left_float = 0.0; $left_float < 2; $left_float += 0.25) {
    if (($left_float > 1) < 0.5) { echo $left_float, ' '; }
    while ($left_float >= 1.5 && $left_float < 3.5) { $left_float += 1; }
}
echo $left_float, "\n";

// Each character, from both ends, into the string it comes from too.
$whole_word = 'hello';
for ($byte_offset = -5; $byte_offset < 5; $byte_offset++) {
    $copied_word = $whole_word;
    $copied_word = $copied_word[$byte_offset];
    echo $whole_word[$byte_offset], $copied_word;
}
echo "\n", @$whole_word[9], @$whole_word[-6], @$whole_word[5], "end\n";

// A target that something else holds, that is long, or that is a part.
$short_number = 42;
$long_text = 'a text that is long enough to have a block of its own, and more';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $joined_text = $long_text . $short_number;
    $other_text = $joined_text;
    $joined_text = $short_number . $long_text;
    $joined_text = $joined_text . $short_number;
    $joined_text = $short_number . $joined_text;
    $other_text = $short_number . 'x';
    $other_text = '1234567' . $short_number;
    $other_text = $other_text . 9999;
    echo $joined_text, ' ', $other_text, "\n";
    $short_number = $short_number * 15;
}
