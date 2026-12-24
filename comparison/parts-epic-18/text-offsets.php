<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// elements of an array inside a string. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$label_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $label_number = rand(0, 999);
    $label_items['name'] = 'n' . $label_number;
    $label_items[3] = $label_number;
    $label_text = "[$label_items[name]] {$label_items['name']}: $label_items[3]";
    $label_total += $label_text === '[n' . $label_number . '] n' . $label_number . ': ' . $label_number;
    $label_check++;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
