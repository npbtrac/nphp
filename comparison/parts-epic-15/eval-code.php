<?php
// One part of script-epic-15.php alone, in its loop of 1,000,000
// turns: eval with new code in each turn, and its return. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$named_total = 0;
$named_check = 0;
$call_total = 0;
$call_check = 0;
$exists_count = 0;
$exists_check = 0;
$constant_total = 0;
$constant_check = 0;
$eval_total = 0;
$eval_check = 0;
$place_count = 0;
$place_check = 0;
$turn_count = 0;
define('LIMIT_0', 0);
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // eval: new code in each turn, its return, and its variables.
    // ($slot_number is set here as the whole script's first part does.)
    $slot_number = rand(0, 3);
    $eval_number = rand(0, 1000);
    $eval_result = eval('return ' . $eval_number . ' * 2 + $slot_number;');
    eval('$eval_copy = ' . $eval_number . ';');
    $eval_total = $eval_total + $eval_result + $eval_copy;
    $eval_check = $eval_check + $eval_number * 3 + $slot_number;
}
function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function add_part_2($part_value) { return $part_value + 2; }
function add_part_3($part_value) { return $part_value + 3; }
function count_values($first_value) {
    return func_num_args() + func_get_arg(0) - $first_value;
}
echo 1;
