<?php
// One part of script-epic-18.php alone, in 1,000,000 turns: current, key,
// next, prev, reset, end and pos of an array.
// The numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$value_total = 0;
$value_check = 0;
$key_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $first_number = rand(1, 1000);
    $last_number = rand(1, 1000);
    $number_items = [$first_number, 5, 'last' => $last_number];
    $value_total += current($number_items) + next($number_items) + end($number_items);
    $key_total += key($number_items) === 'last';
    $value_total += prev($number_items) + reset($number_items) + pos($number_items);
    $value_check += 3 * $first_number + $last_number + 10;
}
echo $value_total, ' ', $value_check, "\n";
echo $key_total, ' ', $turn_count, "\n";
echo $turn_count, ' ', $turn_index, "\n";
