<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// in_array and array_search in a list of 100 whole numbers, one of them new
// in each turn. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$search_total = 0;
$search_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 99);
    $wanted_number = rand(1, 1000);
    $number_list[$place_number] = $wanted_number;
    $found_place = array_search($wanted_number, $number_list);
    $search_total += $number_list[$found_place] + in_array($wanted_number, $number_list, true);
    $search_total += in_array($wanted_number + 1000, $number_list) ? 1 : 0;
    $search_check += $wanted_number + 1;
}
echo $search_total, ' ', $search_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
