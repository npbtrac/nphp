<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// arrays inside arrays, made and changed in one statement. The numbers are
// in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$group_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $group_number = rand(0, 9);
    $item_number = rand(0, 9);
    $group_items[$group_number]['total'] ??= 0;
    $group_items[$group_number]['total'] += $item_number;
    $group_items[$group_number]['last'][$item_number] = $turn_index;
    $label_total += $group_items[$group_number]['last'][$item_number] - $turn_index + $item_number;
    $label_check += $item_number;
    $new_group['a']['b'][] = $item_number;
    $label_total += $new_group['a']['b'][0];
    $label_check += $item_number;
    unset($new_group);
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
