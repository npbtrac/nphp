<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns: an
// array of labels, written and read by its keys in every turn. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$label_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $label_number = rand(0, 999);
    $label_key = 'k' . $label_number % 50;
    $label_text = 'label ' . $label_number;
    $label_items[$label_key] = $label_text;
    $label_total += $label_items[$label_key] === 'label ' . $label_number;
    $label_items['last'] = $label_number;
    $label_check += $label_items['last'];
    $label_total += $label_number;
    $label_check++;
}
echo count($label_items), "\n";
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
