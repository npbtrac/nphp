<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_push of one value and of several, and array_pop. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$number_stack = [];
$name_stack = [];
$push_total = 0;
$push_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $new_number = rand(1, 1000);
    $push_total += array_push($number_stack, $new_number);
    array_push($number_stack, $turn_index, $new_number);
    array_push($name_stack, 'n' . $new_number);
    $push_total += array_pop($number_stack) + array_pop($number_stack);
    $push_check += 1 + $new_number + $turn_index;
    $push_total += count($number_stack) + (array_pop($name_stack) === 'n' . $new_number);
    $push_check += 2;
    $push_total += array_pop($number_stack);
    $push_check += $new_number;
}
echo $push_total, ' ', $push_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
