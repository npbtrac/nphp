<?php
// A large part of epic 18, measured by hand and not in CI: the statements
// of parts-epic-18/table-labels.php on a table of 100,000 keys, a string
// worked out in every turn. More keys than nphp keeps places for. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$label_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $label_number = rand(0, 99999);
    $label_key = 'k' . $label_number;
    $label_text = 'label ' . $label_number;
    $label_items[$label_key] = $label_text;
    $label_total += $label_items[$label_key] === 'label ' . $label_number;
    $label_items['last'] = $label_number;
    $label_check += $label_items['last'];
    $label_total += $label_number;
    $label_check++;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
