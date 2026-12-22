<?php
// Functions found by '<text>' . $right, whose name only the call reads
// (improvement 15.2): the number on the right finds the function again
// with no name put together, in both modes.
function add_step_0($step_value) { return $step_value; }
function add_step_1($step_value) { return $step_value + 1; }
function add_step_2($step_value) { return $step_value + 2; }
function add_step_3($step_value) { return $step_value + 3; }
function add_step_4($step_value) { return $step_value + 4; }
function add_step_5($step_value) { return $step_value + 5; }
function add_step_12($step_value) { return $step_value + 12; }
function other_step_1($step_value) { return $step_value * 100; }

// More functions than a place keeps, each found again by turns.
$found_total = 0;
for ($round_index = 0; $round_index < 60; $round_index++) {
    $found_total = $found_total + call_user_func('ADD_STEP_' . ($round_index % 6), $round_index);
}
echo $found_total, "\n";

// The same number after two texts, in two places of one loop.
for ($round_index = 0; $round_index < 3; $round_index++) {
    $step_number = 1;
    echo call_user_func('add_step_' . $step_number, $round_index), ' ',
        call_user_func('other_step_' . $step_number, $round_index), "\n";
}

// One place, whose right side changes its type: a whole number, a
// string of the same digits, a string of others, a float and true.
function call_step($right_value) {
    return call_user_func('add_step_' . $right_value, 10);
}
echo call_step(1), ' ', call_step('1'), ' ', call_step('12'), ' ', call_step(12), "\n";
echo call_step(2.0), ' ', call_step(true), ' ', call_step(2), ' ', call_step('2'), "\n";

// A number no function has, met after ones that were kept: PHP's error.
function call_missing($first_number) {
    for ($step_number = $first_number; $step_number > -3; $step_number--) {
        echo $step_number, ': ', call_user_func('add_step_' . $step_number, 7), "\n";
    }
}
call_missing(3);
