<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_replace of a list and of an array with keys. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}

$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$replace_total = 0;
$replace_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $replaced_list = array_replace($number_list, [$place_number => $new_number]);
    $replace_total += $replaced_list[$place_number] + count($replaced_list);
    $replaced_items = array_replace($name_items, ['k' . $place_number => $new_number], ['k0' => 7]);
    $replace_total += $replaced_items['k0'] + count($replaced_items);
    $replace_check += $new_number + 47;
}
echo $replace_total, ' ', $replace_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
