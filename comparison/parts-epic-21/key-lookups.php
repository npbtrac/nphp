<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_key_exists and key_exists of whole numbers and of strings, there and
// not there. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_items = [];
$name_items = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_items[3 * $item_index] = $item_index;
    $name_items['k' . 2 * $item_index] = null;
}
$lookup_total = 0;
$lookup_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $key_number = rand(0, 299);
    $lookup_total += array_key_exists($key_number, $number_items) ? 1 : 0;
    $lookup_check += $key_number % 3 === 0 ? 1 : 0;
    $key_name = 'k' . $key_number;
    $lookup_total += array_key_exists($key_name, $name_items) ? 1 : 0;
    $lookup_total += key_exists($key_number, $name_items) ? 1 : 0;
    $lookup_check += $key_number % 2 === 0 && $key_number < 200 ? 1 : 0;
}
echo $lookup_total, ' ', $lookup_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
