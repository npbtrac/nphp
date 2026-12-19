<?php
// One part of script-epic-15.php alone, in its loop of 1,000,000
// turns: __FILE__, __DIR__ and __LINE__. The numbers are in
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
    // __FILE__, __DIR__ and __LINE__.
    $place_text = __DIR__ . '/script-epic-15.php';
    if ($place_text === __FILE__) { $place_count++; }
    $place_count = $place_count + __LINE__ - __LINE__;
    $place_check++;

}
function add_part_0($part_value) { return $part_value; }
function add_part_1($part_value) { return $part_value + 1; }
function add_part_2($part_value) { return $part_value + 2; }
function add_part_3($part_value) { return $part_value + 3; }
function count_values($first_value) {
    return func_num_args() + func_get_arg(0) - $first_value;
}
echo 1;
