<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns: a
// list that gets ten values, one by one, read again by their places. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $number_list = [];
    $first_number = rand(1, 1000);
    for ($item_index = 0; $item_index < 10; $item_index++) {
        $number_list[] = $first_number + $item_index;
    }
    for ($item_index = 0; $item_index < 10; $item_index++) {
        $label_total += $number_list[$item_index];
    }
    $label_check += 10 * $first_number + 45;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
