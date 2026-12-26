<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// `global` and `static` in a branch, `static` with a first value that is
// worked out, and a variable of each that is passed by reference. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$even_total = 0;
$other_total = 0;
$branch_check = 0;
$start_number = rand(1, 1000);
$worked_total = 0;
$worked_check = $start_number;
$passed_total = 0;
$passed_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $other_total += add_chosen($added_number);
    $branch_check += $added_number;
    $worked_total = add_worked($added_number, $start_number);
    $worked_check += $added_number;
    pass_total($added_number);
    $passed_check += $added_number;
}

function add_chosen($added_number) {
    if ($added_number % 2 == 0) {
        global $even_total;
        $even_total += $added_number;
        return 0;
    }
    return $added_number;
}
function start_sum($start_number) {
    return $start_number;
}
function add_worked($added_number, $start_number) {
    static $worked_sum = start_sum($start_number);
    $worked_sum += $added_number;
    return $worked_sum;
}
function pass_total($added_number) {
    global $passed_total;
    add_into($passed_total, $added_number);
}
function add_into(&$some_total, $added_number) {
    $some_total += $added_number;
}
echo $even_total + $other_total, ' ', $branch_check, "\n";
echo $worked_total, ' ', $worked_check, "\n";
echo $passed_total, ' ', $passed_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
