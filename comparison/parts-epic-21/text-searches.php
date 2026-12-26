<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// in_array and array_search in a list of 100 strings, one of them new in
// each turn. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$name_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $name_list[] = 'name ' . rand(1, 1000);
}
$search_total = 0;
$search_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 99);
    $wanted_name = 'name ' . rand(1, 1000);
    $name_list[$place_number] = $wanted_name;
    $found_place = array_search($wanted_name, $name_list, true);
    $search_total += ($name_list[$found_place] === $wanted_name) + in_array($wanted_name, $name_list);
    $search_check += 2;
}
echo $search_total, ' ', $search_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
