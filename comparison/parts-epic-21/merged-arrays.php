<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_merge of two lists, of a list with new values, and of two
// arrays with keys. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}

$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$merge_total = 0;
$merge_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $number_list[$place_number] = $new_number;
    $name_items['k' . $place_number] = $new_number;
    $merged_list = array_merge($number_list, [$new_number, $turn_index]);
    $merge_total += $merged_list[$place_number] + $merged_list[21];
    $merge_check += $new_number + $turn_index;
    $merged_list = array_merge($number_list, $merged_list);
    $merge_total += $merged_list[20 + $place_number] + count($merged_list);
    $merge_check += $new_number + 42;
    $merged_items = array_merge($name_items, ['k3' => $place_number, 'new' => $new_number]);
    $merge_total += $merged_items['k3'] + $merged_items['new'] + count($merged_items);
    $merge_check += $place_number + $new_number + 21;
}
echo $merge_total, ' ', $merge_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
