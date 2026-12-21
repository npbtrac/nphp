<?php
// A string joined only to be compared with == != === or !== is compared
// part by part, without the joined string: each value of each type in
// each place, a string that looks like a number, an unset variable and NAN.
function pick_text($text_index) {
    if ($text_index == 0) { return 'n12'; }
    if ($text_index == 1) { return ''; }
    if ($text_index == 2) { return '12'; }
    if ($text_index == 3) { return ' 12'; }
    if ($text_index == 4) { return 'abc'; }
    if ($text_index == 5) { return '1e3'; }
    if ($text_index == 6) { return 'n12-5:1'; }
    if ($text_index == 7) { return 'n-5x'; }
    if ($text_index == 8) { return 5; }
    if ($text_index == 9) { return 1.5; }
    if ($text_index == 10) { return null; }
    return '.5';
}
function pick_part($part_index) {
    if ($part_index == 0) { return 5; }
    if ($part_index == 1) { return -5; }
    if ($part_index == 2) { return 0; }
    if ($part_index == 3) { return 1.5; }
    if ($part_index == 4) { return -0.0; }
    if ($part_index == 5) { return 1e20; }
    if ($part_index == 6) { return true; }
    if ($part_index == 7) { return false; }
    if ($part_index == 8) { return null; }
    if ($part_index == 9) { return 'n12'; }
    if ($part_index == 10) { return '-5'; }
    if ($part_index == 11) { return 12; }
    return ':1';
}
$t = '';
for ($i = 0; $i < 12; $i++) {
    for ($j = 0; $j < 13; $j++) {
        $a = pick_text($i);
        $b = pick_part($j);
        if ($a === 'n12' . $b) { $t .= 'A'; } else { $t .= 'a'; }
        if ($a == $b . '') { $t .= 'B'; } else { $t .= 'b'; }
        if ($a != 'n' . $b . 'x') { $t .= 'C'; } else { $t .= 'c'; }
        if ($a !== $b . '-5' . ':1') { $t .= 'D'; } else { $t .= 'd'; }
        if ('12' == $b . $a) { $t .= 'E'; } else { $t .= 'e'; }
        if ($a == "$b") { $t .= 'F'; } else { $t .= 'f'; }
        if ($a . $b === $a) { $t .= 'G'; } else { $t .= 'g'; }
        if ($a == 'n1' . '2' . $b . $b) { $t .= 'H'; } else { $t .= 'h'; }
    }
    $t .= "\n";
}
if ($undefined_one === 'x' . $t) { $t .= 'I'; }
if ('x' . $undefined_two == 'x') { $t .= 'J'; }
$f = NAN;
if ('NAN' == $f . '') { $t .= 'K'; }
if ('NAN' === 'NA' . 'N') { $t .= 'L'; }
echo $t, "\n";

$same_count = 0; $differ_count = 0; $loose_count = 0;
for ($i = 0; $i < 3000; $i++) {
    $left_number = $i % 7;
    $number_text = 'n' . ($i % 5);
    $mixed_text = 'n' . ($i % 3) . '-' . ($i % 4) . ":1\n";
    if ($mixed_text === $number_text . '-' . $left_number . ":1\n") { $same_count++; }
    if ($mixed_text !== $number_text . '-' . $left_number . ":1\n") { $differ_count++; }
    if ($number_text == 'n' . $left_number) { $loose_count++; }
    if ($number_text != 'n' . $left_number . '') { $loose_count += 2; }
    if ('n' . ($i % 2) == $number_text) { $loose_count += 5; }
}
echo $same_count, ' ', $differ_count, ' ', $loose_count, "\n";
