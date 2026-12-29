<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_unique of whole numbers and of strings. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$number_list = [];
$name_list = [];
for ($item_index = 0; $item_index < 50; $item_index++) {
    $number_list[] = $item_index % 20;
    $name_list[] = 'n' . $item_index % 20;
}
$unique_total = 0;
$unique_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(20, 49);
    $new_number = rand(0, 19);
    $number_list[$place_number] = $new_number;
    $name_list[$place_number] = 'n' . $new_number;
    $unique_numbers = array_unique($number_list);
    $unique_total += count($unique_numbers) + $unique_numbers[$new_number];
    $unique_names = array_unique($name_list);
    $unique_total += count($unique_names) + ($unique_names[$new_number] === 'n' . $new_number);
    $unique_check += $new_number + 41;
}
echo $unique_total, ' ', $unique_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
