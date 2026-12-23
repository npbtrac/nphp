<?php
// Arguments given by name to a function found by its name, to
// call_user_func and to one of nphp's own functions, in a loop of
// 1,000,000 turns. Not in script-epic-19.php yet: it doesn't meet the goals
// of a part. comparison/compare_parts.py measures it.
$found_total = 0;
$found_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // By name through $name() and call_user_func, func_num_args with
    // default values, and one of nphp's own functions.
    $found_name = rand(0, 1) ? 'count_values' : 'COUNT_VALUES';
    $found_number = rand(1, 1000);
    $found_total += $found_name(second_value: $found_number);
    $found_total += call_user_func('add_step', step_number: 1, some_number: $found_number);
    $found_total += count(value: [$found_number, 2]);
    $found_check += 2 * $found_number + 9;
}

function add_step($some_number, $step_number = 3) {
    return $some_number + $step_number;
}
function count_values($first_value = 1, $second_value = 2, $third_value = 3) {
    return func_num_args() + $first_value + $second_value + $third_value;
}
echo $found_total, ' ', $found_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
