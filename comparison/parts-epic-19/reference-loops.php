<?php
// One part of script-epic-19.php alone, in 1,000,000 turns: 10,000
// passes of a foreach by reference over a list of 100 values, which each
// pass makes anew. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$changed_total = 0;
$changed_check = 0;
$turn_count = 0;
for ($pass_index = 0; $pass_index < 10000; $pass_index++) {
    $first_value = rand(1, 1000);
    $value_step = rand(1, 9);
    $number_list = [];
    for ($item_index = 0; $item_index < 100; $item_index++) {
        $number_list[] = $first_value + $item_index * $value_step;
    }
    foreach ($number_list as &$number_value) {
        $turn_count++;
        $number_value += $value_step;
    }
    unset($number_value);
    $changed_total += $number_list[0] + $number_list[99];
    $changed_check += 2 * $first_value + 101 * $value_step;
}
echo $changed_total, ' ', $changed_check, "\n";
echo $turn_count, ' ', $pass_index * 100, "\n";
