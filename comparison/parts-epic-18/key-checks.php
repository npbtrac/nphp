<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// isset, empty, ?? and unset on the keys of an array. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$check_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $check_number = rand(0, 99);
    $check_items[$check_number] = $check_number;
    $label_total += isset($check_items[$check_number]);
    $label_total += isset($check_items['none' . $check_number]) ? 1 : 0;
    $label_total += empty($check_items[$check_number]) ? 0 : 1;
    $label_total += $check_items['none'] ?? $check_number;
    unset($check_items[$check_number]);
    $label_total += isset($check_items[$check_number]) ? 1 : 0;
    $label_check += 1 + ($check_number > 0) + $check_number;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
