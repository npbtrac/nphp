<?php
// One part of epic 19 alone, in a loop of 100,000 turns: functions with a
// parameter by reference that code from `eval` declared, called by the
// script, and the script's own, called by code from `eval`. The numbers are
// in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
eval('
    function add_late(&$some_total, $added_number) {
        $some_total += $added_number;
    }
    function &pick_total(&$total_list, $total_name) {
        return $total_list[$total_name];
    }
');
$called_total = 0;
$total_list = ['north' => 0, 'south' => 0];
$given_total = 0;
$total_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 100000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    $total_check += $added_number;
    // The function of eval's code gets a variable of the script.
    add_late($called_total, $added_number);
    // It gives a reference to an element of a list.
    $side_name = rand(0, 1) ? 'north' : 'south';
    $side_total = &pick_total($total_list, $side_name);
    $side_total += $added_number;
    unset($side_total);
    // The script's function gets a variable from eval's code.
    eval('add_own($given_total, $added_number);');
}

function add_own(&$some_total, $added_number) {
    $some_total += $added_number;
}
echo $called_total, ' ', $total_check, "\n";
echo $total_list['north'] + $total_list['south'], ' ', $total_check, "\n";
echo $given_total, ' ', $total_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
