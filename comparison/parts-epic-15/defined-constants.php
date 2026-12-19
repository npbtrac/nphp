<?php
// One part of script-epic-15.php alone, in its loop of 1,000,000
// turns: define, defined and constant. The numbers are in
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
    // Constants made while the script runs: define, defined, constant.
    $constant_number = rand(0, 9);
    $constant_name = 'LIMIT_' . $constant_number;
    if (!defined($constant_name)) {
        define($constant_name, $constant_number * 10);
    }
    $constant_total = $constant_total + constant($constant_name) + LIMIT_0;
    $constant_check = $constant_check + $constant_number * 10;
    $other_number = rand(0, 9);
    if (defined('LIMIT_' . $other_number)) {
        $constant_total = $constant_total + constant('LIMIT_' . $other_number);
        $constant_check = $constant_check + $other_number * 10;
    }
}
function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function add_part_2($part_value) { return $part_value + 2; }
function add_part_3($part_value) { return $part_value + 3; }
function count_values($first_value) {
    return func_num_args() + func_get_arg(0) - $first_value;
}
echo 1;
