<?php
// Improvement 14.2: a call whose function has an `if`, a `?:`, a loop or
// a `return` before its end, and a call with more values than its
// function has parameters, have the function's body copied where they
// are. Each must do what the call does: PHP's warnings, a function that
// gives `null`, the extra values worked out in order, and the stack trace
// of an error in the body, with every value passed.
function add_two($first_number, $second_number) {
    return $first_number + $second_number;
}
function keep_first($first_number) {
    return $first_number;
}
function divide_two($first_number, $second_number) {
    return $first_number % $second_number;
}
$set_value = 5;
function sign_of($given_number) {
    if ($given_number < 0) {
        return -1;
    }
    if ($given_number == 0) {
        return 0;
    }
    return 1;
}
function pick_larger($left_number, $right_number) {
    return $left_number > $right_number ? $left_number : $right_number;
}
function both_set($left_value, $right_value) {
    return $left_value && $right_value;
}
function maybe_set($given_number) {
    if ($given_number > 2) {
        $kept_value = $given_number * 2;
    }
    return $kept_value;
}
function no_return($given_number) {
    if ($given_number > 2) {
        echo "big\n";
    }
}
function sum_up($limit_number) {
    $total_number = 0;
    for ($turn_index = 0; $turn_index < $limit_number; $turn_index++) {
        $total_number += $turn_index;
    }
    return $total_number;
}
function divide_or_zero($left_number, $right_number) {
    if ($left_number > 100) {
        return 0;
    }
    return $left_number / $right_number;
}
function modulo_after($left_number, $right_number) {
    if ($left_number > 100) {
        return 0;
    }
    return $left_number % $right_number;
}
function sum_down($given_number) {
    if ($given_number <= 0) {
        return 0;
    }
    return $given_number + sum_down($given_number - 1);
}
function name_of($given_number) {
    if ($given_number === 1) return 'one';
    elseif ($given_number === 2) return 'two';
    return 'many';
}
$set_value = 5;
echo add_two(1, 2, 3), ' ', add_two(1, 2, $set_value), ' ', add_two(1, 2, $missing_value), "\n";
echo keep_first($set_value, $set_value = 9, $set_value), ' ', $set_value, "\n";
echo keep_first('a', 1.5, true, null, 'x' . $set_value), "\n";
$turn_total = 0;
for ($turn_index = 0; $turn_index < 5; $turn_index++) {
    $turn_total = $turn_total + add_two($turn_index, 1, $turn_total);
}
echo $turn_total, "\n";
echo divide_two(7, 2, 'extra', $set_value), "\n";
// A variable set in one turn has no value in the next call.
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    echo maybe_set($turn_index % 2 == 0 ? 5 : 1), "|\n";
}
$all_text = '';
for ($loop_index = -3; $loop_index < 6; $loop_index++) {
    $all_text .= sign_of($loop_index) . ',' . pick_larger($loop_index, 2) . ','
        . (both_set($loop_index, $loop_index - 1) ? 'true' : 'false') . ',' . sum_up($loop_index)
        . ',' . name_of($loop_index) . ',' . sign_of($loop_index * 1.5) . ',' . sign_of("$loop_index") . "\n";
    echo no_return($loop_index) === null ? "NULL\n" : "set\n";
}
echo $all_text;
echo maybe_set(5), "\n";
echo maybe_set(1), "|\n";
echo maybe_set(7), "\n";
echo sum_down(10), "\n";
echo sign_of(null), sign_of(true), sign_of('abc'), "\n";
echo divide_or_zero(7, 2), divide_or_zero(700, 0), "\n";
echo modulo_after(7, 0), "\n";
