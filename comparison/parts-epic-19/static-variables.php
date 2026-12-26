<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// functions that keep a counter, a sum and a list of the last values in
// `static` variables. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$call_total = 0;
$sum_total = 0;
$sum_check = 0;
$last_total = 0;
$last_check = 0;
$last_number = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $call_total = count_calls();
    $sum_total = keep_sum($added_number);
    $sum_check += $added_number;
    $last_total += swap_last($added_number);
    $last_check += $last_number;
    $last_number = $added_number;
}

function count_calls() {
    static $call_count = 0;
    return ++$call_count;
}
function keep_sum(int $added_number): int {
    static $kept_sum = 0;
    $kept_sum += $added_number;
    return $kept_sum;
}
function swap_last($given_number) {
    static $last_items = [0, 0], $item_place = 0;
    $last_items[$item_place] = $given_number;
    $item_place = 1 - $item_place;
    return $last_items[$item_place];
}
echo $call_total, ' ', $turn_index, "\n";
echo $sum_total, ' ', $sum_check, "\n";
echo $last_total, ' ', $last_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
