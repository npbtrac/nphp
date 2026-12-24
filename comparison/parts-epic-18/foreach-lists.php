<?php
// One part of script-epic-18.php alone, in 1,000,000 turns: 10,000 passes
// of a foreach over a list of 100 values, which each pass makes anew.
// The numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$value_total = 0;
$value_check = 0;
$place_total = 0;
$turn_count = 0;
for ($pass_index = 0; $pass_index < 10000; $pass_index++) {
    $first_value = rand(1, 1000);
    $value_step = rand(1, 9);
    $number_list = [];
    for ($item_index = 0; $item_index < 100; $item_index++) {
        $number_list[] = $first_value + $item_index * $value_step;
    }
    foreach ($number_list as $number_value) {
        $turn_count++;
        $value_total += $number_value;
    }
    foreach ($number_list as $number_place => $number_value) {
        if ($number_value < $first_value) { break; }
        $place_total += $number_place;
    }
    $value_check += 100 * $first_value + 4950 * $value_step;
}
echo $value_total, ' ', $value_check, "\n";
echo $place_total, ' ', $pass_index * 4950, "\n";
echo $turn_count, ' ', $pass_index * 100, "\n";
