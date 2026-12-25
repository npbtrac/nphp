<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// a variable that is a reference to an element, picked in each turn, and
// one to what a function gives. The numbers are in dev-
// docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$pair_list = [0, 0];
$pair_check = 0;
$picked_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $item_place = rand(0, 1);
    $shared_item = &$pair_list[$item_place];
    $shared_item += $added_number;
    $picked_item = &pick_item($pair_list, 1 - $item_place);
    $picked_item -= $added_number;
    $picked_total += $shared_item + $picked_item;
}
unset($shared_item, $picked_item);

function &pick_item(&$some_list, $item_place) {
    return $some_list[$item_place];
}
echo $pair_list[0] + $pair_list[1], ' ', $pair_check, "\n";
echo $picked_total, ' ', $pair_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
