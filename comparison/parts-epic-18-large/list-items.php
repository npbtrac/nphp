<?php
// A large part of epic 18, measured by hand and not in CI: one list of
// 1,000,000 whole numbers, filled one by one, then read by a place from
// rand() in each of 1,000,000 turns. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$number_list = [];
$first_number = rand(1, 1000);
for ($item_index = 0; $item_index < 1000000; $item_index++) {
    $number_list[] = $first_number + $item_index;
}
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $item_place = rand(0, 999999);
    $label_total += $number_list[$item_place];
    $label_check += $first_number + $item_place;
    $number_list[$item_place] = $first_number + $item_place;
}
echo $label_total, ' ', $label_check, "\n";
echo count($number_list), " 1000000\n";
echo $turn_count, ' ', $turn_index, "\n";
