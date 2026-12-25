<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// $GLOBALS read and written by key in a function, by a name written in the
// script and by one worked out. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
function add_number($added_number)
{
    $GLOBALS['number_total'] += $added_number;
    $GLOBALS['number_list'][$added_number % 10] = $added_number;
    $total_name = 'total_' . $added_number % 4;
    $GLOBALS[$total_name] += $added_number;
    return $GLOBALS['number_list'][$added_number % 10];
}
$number_total = 0;
$number_list = [];
$total_0 = 0;
$total_1 = 0;
$total_2 = 0;
$total_3 = 0;
$given_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $given_total += add_number(rand(1, 1000));
}
echo $number_total, ' ', $given_total, "\n";
echo $total_0 + $total_1 + $total_2 + $total_3, ' ', $given_total, "\n";
echo $turn_count, ' ', $turn_index, "\n";
