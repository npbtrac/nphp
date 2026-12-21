<?php
// Comparisons of a whole number with a string, of two strings, and of a
// float with a whole number, in a loop (improvement 13.2): strings of
// digits take a shorter way, and every other string the rules. Then the
// start of a `while` whose test meets a float or a string, and two
// additions in a row on values that aren't whole numbers.

function pick_text_value($pick_index)
{
    if ($pick_index == 0) { return '5'; }
    if ($pick_index == 1) { return '05'; }
    if ($pick_index == 2) { return '007'; }
    if ($pick_index == 3) { return '-5'; }
    if ($pick_index == 4) { return '+5'; }
    if ($pick_index == 5) { return ' 5'; }
    if ($pick_index == 6) { return '5 '; }
    if ($pick_index == 7) { return '5.0'; }
    if ($pick_index == 8) { return '5e0'; }
    if ($pick_index == 9) { return ''; }
    if ($pick_index == 10) { return 'abc'; }
    if ($pick_index == 11) { return '999999999999999999'; }
    if ($pick_index == 12) { return '9999999999999999999'; }
    if ($pick_index == 13) { return '99999999999999999999'; }
    if ($pick_index == 14) { return '9223372036854775807'; }
    if ($pick_index == 15) { return '9223372036854775808'; }
    if ($pick_index == 16) { return '0'; }
    if ($pick_index == 17) { return '00'; }
    if ($pick_index == 18) { return '1e3'; }
    return '0x1A';
}

function pick_number_value($pick_index)
{
    if ($pick_index == 0) { return 5; }
    if ($pick_index == 1) { return -5; }
    if ($pick_index == 2) { return 0; }
    if ($pick_index == 3) { return 999999999999999999; }
    if ($pick_index == 4) { return PHP_INT_MAX; }
    return 1000;
}

function pick_float_value($pick_index)
{
    if ($pick_index == 0) { return 5.0; }
    if ($pick_index == 1) { return 0.5; }
    if ($pick_index == 2) { return -0.0; }
    if ($pick_index == 3) { return NAN; }
    if ($pick_index == 4) { return INF; }
    return 9.2233720368547758E+18;
}

// Every operator in an `if`, then in a value, then `<=>`.
function mark_pair($left_value, $right_value)
{
    $pair_marks = '';
    if ($left_value == $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value != $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value === $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value !== $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value < $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value <= $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value > $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    if ($left_value >= $right_value) { $pair_marks .= 'T'; } else { $pair_marks .= 'F'; }
    $pair_marks .= ' ';
    $pair_marks .= ($left_value == $right_value) ? 'T' : 'F';
    $pair_marks .= ($left_value < $right_value) ? 'T' : 'F';
    $pair_marks .= ($left_value >= $right_value) ? 'T' : 'F';
    $pair_marks .= ' ' . ($left_value <=> $right_value);
    return $pair_marks;
}

// A whole number and a string, both ways, in the script's own loop too.
for ($number_index = 0; $number_index < 6; $number_index++) {
    $number_value = pick_number_value($number_index);
    $line_marks = $number_value . ':';
    for ($text_index = 0; $text_index < 20; $text_index++) {
        $text_value = pick_text_value($text_index);
        $first_mark = $number_value == $text_value ? 'T' : 'F';
        $second_mark = $text_value < $number_value ? 'T' : 'F';
        if ($number_value != $text_value) { $first_mark .= 'n'; }
        if ($text_value >= $number_value) { $second_mark .= 'g'; }
        $line_marks .= ' ' . $first_mark . $second_mark;
    }
    echo $line_marks, "\n";
}
for ($number_index = 0; $number_index < 6; $number_index++) {
    for ($text_index = 0; $text_index < 20; $text_index++) {
        echo $number_index, ' ', $text_index, ' ',
            mark_pair(pick_number_value($number_index), pick_text_value($text_index)), ' ',
            mark_pair(pick_text_value($text_index), pick_number_value($number_index)), "\n";
    }
}

// Two strings: of digits, of other numbers, and of none.
for ($first_index = 0; $first_index < 20; $first_index++) {
    $line_marks = $first_index . ':';
    for ($second_index = 0; $second_index < 20; $second_index++) {
        $first_text = pick_text_value($first_index);
        $second_text = pick_text_value($second_index);
        $equal_mark = $first_text == $second_text ? 'T' : 'F';
        if ($first_text < $second_text) { $equal_mark .= 'l'; }
        $line_marks .= ' ' . $equal_mark . mark_pair($first_text, $second_text);
    }
    echo $line_marks, "\n";
}

// A float and a whole number, NAN and INF too.
for ($float_index = 0; $float_index < 6; $float_index++) {
    $float_value = pick_float_value($float_index);
    for ($number_index = 0; $number_index < 6; $number_index++) {
        $number_value = pick_number_value($number_index);
        $below_mark = $float_value < $number_value ? 'T' : 'F';
        if ($number_value == $float_value) { $below_mark .= 'e'; }
        echo $float_index, ' ', $number_index, ' ', $below_mark, ' ',
            mark_pair($float_value, $number_value), ' ',
            mark_pair($number_value, $float_value), "\n";
    }
}

// A `while` whose test meets a float, a string and `null`.
$loop_count = 0;
for ($turn_index = 0; $turn_index < 4; $turn_index++) {
    $down_value = 2.5;
    if ($turn_index == 1) { $down_value = '3'; }
    if ($turn_index == 2) { $down_value = null; }
    if ($turn_index == 3) { $down_value = '1.5'; }
    while ($down_value > 0) {
        $down_value--;
        $loop_count++;
    }
    $up_value = 0;
    $end_value = 3;
    if ($turn_index == 1) { $end_value = '2'; }
    if ($turn_index == 2) { $end_value = 1.5; }
    if ($turn_index == 3) { $up_value = 'a'; }
    while ($up_value < $end_value) {
        $up_value++;
        $loop_count += 10;
    }
    var_export_like($down_value);
    var_export_like($up_value);
}
echo $loop_count, "\n";

function var_export_like($shown_value)
{
    if ($shown_value === null) { echo "null\n"; return; }
    if ($shown_value === true) { echo "true\n"; return; }
    if ($shown_value === false) { echo "false\n"; return; }
    echo gettype_like($shown_value), ' ', $shown_value, "\n";
}

function gettype_like($typed_value)
{
    if ($typed_value === (int) $typed_value) { return 'int'; }
    if ($typed_value === (float) $typed_value) { return 'float'; }
    return 'string';
}

// Two additions in a row on a float, strings of numbers, `null`, the
// largest whole number, and the same variable twice.
$first_value = 1;
$second_value = 1;
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    if ($turn_index == 1) { $first_value = 1.5; }
    if ($turn_index == 2) { $second_value = '9'; }
    if ($turn_index == 3) { $first_value = null; $second_value = '2.5'; }
    if ($turn_index == 4) { $first_value = PHP_INT_MAX; $second_value = PHP_INT_MAX - 1; }
    if ($turn_index == 5) { $first_value = '5'; $second_value = -1; }
    $first_value++;
    $second_value--;
    echo gettype_like($first_value), ' ', $first_value, ' ', gettype_like($second_value), ' ', $second_value, "\n";
    $second_value += 2;
    $second_value++;
    $first_value -= 3;
    $first_value -= 3;
    echo $first_value, ' ', $second_value, "\n";
}
