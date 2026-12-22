<?php
// Improvement 15.3: joins gathered in one pass, numbers written whole,
// a string's block used again, and a string kept from turn to turn.

// Parts of every length around the sizes copied whole, before and after
// other parts, up to texts too long to be gathered.
$long_text = '';
for ($part_length = 0; $part_length < 40; $part_length++) {
    $joined_text = '<' . $long_text . '|' . $part_length . '|' . $long_text . '>';
    echo $joined_text, "\n";
    if ($joined_text === '<' . $long_text . '|' . $part_length . '|' . $long_text . '>') { echo 'same '; }
    if ($joined_text !== '<' . $long_text . '|' . $part_length . '|' . $long_text . ']') { echo 'other '; }
    if ($joined_text != '<' . $long_text . '|' . $part_length . '|' . $long_text) { echo "shorter\n"; }
    $long_text = $long_text . 'abcdefghij'[$part_length % 10];
}
for ($text_length = 245; $text_length < 300; $text_length++) {
    $long_text = '';
    for ($char_count = 0; $char_count < $text_length; $char_count++) { $long_text .= 'x'; }
    $joined_text = $long_text . '-' . $text_length . '-' . true . null . 1.5;
    echo $text_length, $joined_text === $long_text . '-' . $text_length . '-' . '1' . 1.5 ? ' same' : ' other', "\n";
}

// The target among its own parts, and shared with another variable.
$grown_text = 'a';
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $kept_text = $grown_text;
    $grown_text = $turn_index . $grown_text . '.' . $grown_text . $turn_index;
    if ($turn_index % 4 == 3) { $grown_text = 'b' . $turn_index . '-' . $turn_index; }
    echo $kept_text, ' ', $grown_text, "\n";
}

// Numbers of every length, with both signs, and floats with none to
// four digits after the point.
$scale_number = 1;
for ($digit_count = 1; $digit_count < 19; $digit_count++) {
    print_number($scale_number - 1);
    print_number($scale_number);
    print_number($scale_number * 9 + 7);
    $scale_number = $scale_number * 10;
}
print_number(PHP_INT_MAX);
function print_number($whole_number) {
    $negative_number = -$whole_number;
    $number_text = '[' . $whole_number . '/' . $negative_number . '/' . $negative_number - 0 . ']';
    echo $number_text, ' ', '[' . $whole_number . ']', ' ', $negative_number . '', "\n";
}
for ($float_number = -3.0; $float_number < 3.0; $float_number += 0.0625) {
    $float_text = $float_number . "\t";
    echo $float_text, '(' . $float_number * 1000 . ',' . $float_number / 100 . ',' . $float_number * 1e9 . ")\n";
}
for ($turn_index = 0; $turn_index < 40; $turn_index++) {
    $random_eighths = ($turn_index * 7919 % 16001 - 8000) / 8;
    $random_tenths = ($turn_index * 7919 % 16001 - 8000) / 10;
    echo $random_eighths . ' ' . $random_tenths . ' ' . $random_tenths / 1000 . ' ' . 1e18 * $turn_index . ' ' . 9223372036854775807 + $turn_index, "\n";
}

// Parts PHP says something about, in their order.
function keep_message($error_level, $error_text) {
    echo '{', $error_text, '}';
    return true;
}
set_error_handler('keep_message');
$handled_text = 'before';
$handled_text = 'a' . $missing_text . 'b' . $other_missing . 'c';
echo $handled_text, "\n";
echo $handled_text === 'a' . $missing_text . 'bc' ? 'same' : 'other', "\n";
$nan_number = NAN;
$handled_text = 'x' . $nan_number . 'y' . 2;
echo $handled_text, "\n";

// A string kept from one turn to the next, let go of in some turns.
$match_count = 0;
for ($turn_index = 0; $turn_index < 30; $turn_index++) {
    $kept_name = 'first';
    if ($kept_name === 'second') { $match_count += 100; }
    if ($turn_index % 7 == 3) { $kept_name = $turn_index; }
    if ($turn_index % 7 == 5) { $kept_name = 'joined' . $turn_index; $match_count++; }
    if ($turn_index % 10 == 9) { echo $kept_name, ' ', $match_count, "\n"; }
    $match_count++;
}
for ($turn_index = 0; $turn_index < 12; $turn_index++) {
    $kept_name = 'one';
    if ($kept_name === 'one') { $match_count++; }
    $kept_name = 'two';
    if ($kept_name !== 'two') { $match_count += 1000; }
    $match_count = $match_count + 2 - 1;
}
echo $kept_name, ' ', $match_count, "\n";

// A condition of every type.
function test_condition($tested_value) {
    $is_missing = !$tested_value;
    if ($tested_value) { echo 'yes'; } else { echo 'no'; }
    echo $is_missing ? '-' : '+', $tested_value && true ? 1 : 0, 3 * ($tested_value == true), ' ';
}
test_condition(true); test_condition(false); test_condition(null);
test_condition(0); test_condition(-1); test_condition(PHP_INT_MIN);
test_condition(0.0); test_condition(-0.0); test_condition(0.1);
test_condition(''); test_condition('0'); test_condition('00'); test_condition('a');
echo "\n";
