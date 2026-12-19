<?php
// One part of script-epic-15.php alone, in its loop of 1,000,000
// turns: $name(), call_user_func, func_num_args and func_get_arg. The numbers are in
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
    // Functions found by their names: $name(), call_user_func, in any
    // case, and the values a function was called with.
    $part_number = rand(0, 3);
    $function_name = 'add_part_' . $part_number;
    $call_value = rand(0, 1000);
    $call_total = $call_total + $function_name($call_value)
        + call_user_func('ADD_PART_' . $part_number, $call_value)
        + count_values($call_value, $part_number, rand(0, 9));
    $call_check = $call_check + ($call_value + $part_number) * 2 + 3;
}
function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function add_part_2($part_value) { return $part_value + 2; }
function add_part_3($part_value) { return $part_value + 3; }
function count_values($first_value) {
    return func_num_args() + func_get_arg(0) - $first_value;
}
echo 1;
