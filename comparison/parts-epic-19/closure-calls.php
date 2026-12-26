<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// closures that use a variable from outside, by its value and by
// reference (`use ($name, &$other)`), and one that keeps a counter in a
// `static` variable, made once and called in every turn. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$outside_number = rand(1, 9);
$added_total = 0;
$added_check = 0;
$shared_total = 0;
$shared_check = 0;
$counted_calls = 0;
$turn_count = 0;
$add_outside = function (int $given_number) use ($outside_number): int {
    return $given_number + $outside_number;
};
$add_shared = function ($given_number) use (&$shared_total) {
    $shared_total += $given_number;
};
$count_calls = function () {
    static $call_count = 0;
    return ++$call_count;
};
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $given_number = rand(1, 1000);
    $added_total += $add_outside($given_number);
    $added_check += $given_number + $outside_number;
    $add_shared($given_number);
    $shared_check += $given_number;
    $counted_calls = $count_calls();
}
echo $added_total, ' ', $added_check, "\n";
echo $shared_total, ' ', $shared_check, "\n";
echo $counted_calls, ' ', $turn_index, "\n";
echo $turn_count, ' ', $turn_index, "\n";
