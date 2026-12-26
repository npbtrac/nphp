<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_rand: one key of a list and of an array with keys, and several. The
// numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$name_items = ['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5];
$pick_total = 0;
$pick_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $picked_key = array_rand($number_list);
    $pick_total += isset($number_list[$picked_key]) ? 1 : 0;
    $picked_name = array_rand($name_items);
    $pick_total += isset($name_items[$picked_name]) ? 1 : 0;
    $picked_list = array_rand($number_list, 5);
    $pick_total += count($picked_list) + ($picked_list[0] < $picked_list[4]);
    $pick_check += 8;
}
echo $pick_total, ' ', $pick_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
