<?php
// One part of epic 19 alone, in a loop of 100,000 turns: `global`, `static`
// and references in code from `eval`, and variables the code around it
// shares. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$north_total = 0;
$south_total = 0;
$kept_total = 0;
$total_check = 0;
$shared_total = 0;
$other_total = &$shared_total;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 100000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $total_check += $added_number;
    // A reference made in eval, to one of two variables.
    $side_name = rand(0, 1) ? 'north' : 'south';
    eval('$chosen_total = &$' . $side_name . '_total; $chosen_total += $added_number;');
    // A variable that shares its value outside.
    eval('$other_total += $added_number;');
    // In a function: a total of the script's own, and a counter.
    $counted_calls = add_kept($added_number);
}
unset($chosen_total);

function add_kept($added_number) {
    static $call_count = 0;
    eval('global $kept_total; $kept_total += $added_number; $call_count++;');
    return $call_count;
}
echo $north_total + $south_total, ' ', $total_check, "\n";
echo $shared_total, ' ', $total_check, "\n";
echo $kept_total, ' ', $total_check, "\n";
echo $counted_calls, ' ', $turn_index, "\n";
echo $turn_count, ' ', $turn_index, "\n";
