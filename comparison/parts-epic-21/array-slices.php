<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_slice of a list and of an array with keys, and array_chunk. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}

$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$slice_total = 0;
$slice_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 9);
    $new_number = rand(1, 1000);
    $number_list[$place_number + 5] = $new_number;
    $name_items['k' . $place_number] = $new_number;
    $list_slice = array_slice($number_list, $place_number, 10);
    $slice_total += $list_slice[5] + count($list_slice);
    $last_slice = array_slice($number_list, -5);
    $slice_total += count($last_slice);
    $slice_check += $new_number + 15;
    $item_slice = array_slice($name_items, $place_number, 5);
    $slice_total += $item_slice['k' . $place_number] + count($item_slice);
    $kept_slice = array_slice($number_list, $place_number, 6, true);
    $slice_total += $kept_slice[$place_number + 5];
    $slice_check += 2 * $new_number + 5;
    $chunk_list = array_chunk($number_list, 5);
    $slice_total += $chunk_list[1 + intdiv($place_number, 5)][$place_number % 5] + count($chunk_list);
    $slice_check += $new_number + 4;
}
echo $slice_total, ' ', $slice_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
