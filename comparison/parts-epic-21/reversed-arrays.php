<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_reverse of a list and of an array with keys. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}

$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$reverse_total = 0;
$reverse_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $number_list[$place_number] = $new_number;
    $name_items['k' . $place_number] = $new_number;
    $reversed_list = array_reverse($number_list);
    $reverse_total += $reversed_list[19 - $place_number] + count($reversed_list);
    $reversed_items = array_reverse($name_items);
    $reverse_total += $reversed_items['k' . $place_number];
    $kept_items = array_reverse($number_list, true);
    $reverse_total += $kept_items[$place_number] + count($kept_items);
    $reverse_check += 3 * $new_number + 40;
}
echo $reverse_total, ' ', $reverse_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
