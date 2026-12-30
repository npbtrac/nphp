<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_change_key_case to lower case and to upper case. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['Name ' . $item_index] = rand(1, 1000);
}
$case_total = 0;
$case_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $name_items['Name ' . $place_number] = $new_number;
    $lower_items = array_change_key_case($name_items);
    $case_total += $lower_items['name ' . $place_number] + count($lower_items);
    $upper_items = array_change_key_case($name_items, CASE_UPPER);
    $case_total += $upper_items['NAME ' . $place_number] + count($upper_items);
    $case_check += 2 * $new_number + 40;
}
echo $case_total, ' ', $case_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
