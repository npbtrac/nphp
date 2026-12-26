<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// a function that adds to a list it gets by reference. The numbers are
// in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$list_total = 0;
$list_check = 0;
$turn_count = 0;
$item_list = [];
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $item_number = rand(1, 1000);
    push_item($item_list, $item_number);
    $list_check += $item_number;
    if (count($item_list) == 100) {
        foreach ($item_list as $item_value) { $list_total += $item_value; }
        $item_list = [];
    }
}

function push_item(&$some_list, $item_number) {
    $some_list[] = $item_number;
}
echo $list_total, ' ', $list_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
