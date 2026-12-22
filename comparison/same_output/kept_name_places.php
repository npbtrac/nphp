<?php
// What places that work out names keep (improvement 15.2), in both
// modes: variables by name, functions found by '<text>' . $number, and
// the values a call gives past its function's parameters.

// Variables by name, read and written again with names the place saw.
function read_named_values($round_count) {
    $named_total = 0;
    for ($round_index = 0; $round_index < $round_count; $round_index++) {
        $slot_name = 'slot_' . ($round_index % 3);
        $$slot_name = $round_index * 2;
        $named_total = $named_total + $$slot_name + ${'slot_' . ($round_index % 3)};
    }
    return $named_total;
}
echo read_named_values(12), "\n";
echo read_named_values(5), "\n";

// More names than a table first holds: it grows, and what places kept
// in it is found again.
function grow_named_table() {
    $grown_total = 0;
    for ($round_index = 0; $round_index < 40; $round_index++) {
        $grown_name = 'grown_' . $round_index;
        $$grown_name = $round_index;
        $first_name = 'grown_0';
        $grown_total = $grown_total + $$first_name + $$grown_name;
    }
    return $grown_total;
}
echo grow_named_table(), "\n";
echo grow_named_table(), "\n";

// A variable unset by name, read again: the warning, then written again.
$kept_name = 'kept_value';
$$kept_name = 5;
echo $$kept_name, "\n";
unset($$kept_name);
echo $$kept_name ?? 'gone', "\n";
$$kept_name = 'back';
echo $$kept_name, "\n";
echo ${'kept_' . 'value'}, "\n";

// A string as the right side, and one that is not a whole number.
$text_index = '1';
$slot_1 = 'one';
echo ${'slot_' . $text_index}, "\n";
$float_index = 1.5;
${'slot_' . $float_index} = 'float';
echo ${'slot_' . $float_index}, "\n";

// Functions found by '<text>' . $number.
function add_step_0($step_value) { return $step_value; }
function add_step_1($step_value) { return $step_value + 1; }
function add_step_2($step_value) { return $step_value + 2; }
function ADD_STEP_3($step_value) { return $step_value + 3; }
$found_total = 0;
for ($round_index = 0; $round_index < 20; $round_index++) {
    $step_number = $round_index % 4;
    $step_name = 'add_step_' . $step_number;
    $found_total = $found_total + $step_name($round_index)
        + call_user_func('ADD_STEP_' . $step_number, $round_index);
}
echo $found_total, "\n";
$text_number = '2';
$text_name = 'add_step_' . $text_number;
echo $text_name(10), " ", call_user_func('add_step_' . $text_number, 10), "\n";

// Values past the parameters: counted, read, and shown in a trace.
function count_given($first_value, $second_value) {
    return func_num_args() * 100 + func_get_arg(0) + func_get_arg(1) + $second_value;
}
function read_given($first_value) {
    $first_value = $first_value + 1;
    return func_get_arg(0) + func_num_args();
}
function read_extra($first_value) {
    return func_get_arg(func_num_args() - 1) . ':' . func_get_arg(0);
}
echo count_given(1, 2), " ", count_given(1, 2, 3, 'four'), "\n";
echo read_given(5), " ", read_given(5, 'x', 'y'), "\n";
echo read_extra('a', 'b', 'c'), " ", read_extra('a'), "\n";
$read_name = 'read_extra';
echo $read_name('p', 'q'), " ", call_user_func('read_' . 'extra', 'r', 's', 't'), "\n";
echo call_user_func('read_extra', 1, 2, 3, 4, 5, 6, 7, 8, 9), "\n";
for ($round_index = 0; $round_index < 3; $round_index++) {
    echo count_given($round_index, $round_index * 2, 'extra_' . $round_index), " ";
}
echo "\n";
function fail_inside($first_value) {
    return func_num_args() + undefined_step($first_value);
}
echo fail_inside(1, 'two', 3.5), "\n";
