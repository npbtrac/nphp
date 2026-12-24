<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// default values worked out when the call needs them, a constant and an
// array the function changes. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
const BASE_NUMBER = 7;
$worked_total = 0;
$worked_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // Default values worked out at the call: a constant, and an array
    // the function changes.
    $worked_number = rand(1, 1000);
    $worked_total += grow_sum($worked_number) + grow_sum($worked_number, 5);
    $worked_check += 2 * $worked_number + 5 + 2 * BASE_NUMBER + 8;
}

function grow_sum($some_number, $base_number = BASE_NUMBER * 2, $number_pair = [1, 2]) {
    $number_pair[] = $some_number;
    return $some_number + $base_number + $number_pair[0] + count($number_pair);
}
echo $worked_total, ' ', $worked_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
