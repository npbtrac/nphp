<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// variables named while the script runs that are reached with `global`,
// shared with `&` and given to a function by reference. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$north_total = 0;
$south_total = 0;
$total_check = 0;
$shared_total = 0;
$changed_total = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $side_name = rand(0, 1) ? 'north' : 'south';
    add_named($side_name . '_total', $added_number);
    $total_check += $added_number;
    $total_name = rand(0, 1) ? 'shared_total' : 'changed_total';
    $chosen_total = &$$total_name;
    $chosen_total += $added_number;
    add_shared($$total_name, $added_number);
}
unset($chosen_total);

function add_named($total_name, $added_number) {
    global $$total_name;
    $$total_name += $added_number;
}
function add_shared(&$some_total, $added_number) {
    $some_total += $added_number;
}
echo $north_total + $south_total, ' ', $total_check, "\n";
echo $shared_total + $changed_total, ' ', 2 * $total_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
