<?php
// A large part of epic 18, measured by hand and not in CI: arrays inside
// arrays, made and changed in one statement, with 100,000 groups. More
// keys than nphp keeps places for. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$group_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $group_number = rand(0, 99999);
    $item_number = rand(0, 9);
    $group_items[$group_number]['total'] ??= 0;
    $group_items[$group_number]['total'] += $item_number;
    $group_items[$group_number]['last'][$item_number] = $turn_index;
    $label_total += $group_items[$group_number]['last'][$item_number] - $turn_index + $item_number;
    $label_check += $item_number;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
