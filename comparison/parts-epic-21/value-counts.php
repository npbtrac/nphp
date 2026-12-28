<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_count_values of whole numbers and of strings. The numbers are in
// dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
$name_list = [];
for ($item_index = 0; $item_index < 50; $item_index++) {
    $number_list[] = rand(1, 20);
    $name_list[] = 'n' . rand(1, 20);
}
$count_total = 0;
$count_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 49);
    $new_number = rand(1, 20);
    $number_list[$place_number] = $new_number;
    $name_list[$place_number] = 'n' . $new_number;
    $number_counts = array_count_values($number_list);
    $name_counts = array_count_values($name_list);
    $count_total += ($number_counts[$new_number] > 0) + ($name_counts['n' . $new_number] > 0);
    $count_total += array_sum($number_counts) + array_sum($name_counts);
    $count_check += 102;
}
echo $count_total, ' ', $count_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
