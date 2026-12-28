<?php
// What epic 19 has built, in a loop of 1,000,000 turns: a function with a
// default value, called with and without it, arguments given by name, to a
// function found by its name too, default values worked out when the call
// needs them, a function declared inside an if, and functions with a body
// in each branch, most with types of parameters and of the returned value,
// a function that adds into a total it gets by reference, in every
// hundredth turn a foreach by reference over a list of 100 values, a
// counter in a static variable, a total reached with global, totals whose
// names are worked out, reached with global and given by reference, a
// closure that uses a variable from outside and an arrow function.
// Every value comes from rand(), so no turn can use what another worked
// out. Totals that must be the same are counted in two ways and printed in
// pairs.
const BASE_NUMBER = 7;
$default_total = 0;
$default_check = 0;
$named_total = 0;
$named_check = 0;
$scaled_total = 0;
$scaled_check = 0;
if (!function_exists('scale_number')) {
    function scale_number(int $given_number, int $scale_factor): int {
        return $given_number * $scale_factor;
    }
}
$chosen_total = 0;
$chosen_check = 0;
$chosen_step = rand(1, 2);
if ($chosen_step == 1) {
    function step_number(int $given_number): int { return $given_number + 1; }
    function join_step(int $given_number): string { return 'one ' . $given_number; }
} else {
    function step_number(int $given_number): int { return $given_number + 2; }
    function join_step(int $given_number): string { return 'two ' . $given_number; }
}
$chosen_word = $chosen_step == 1 ? 'one ' : 'two ';
$found_total = 0;
$found_check = 0;
$worked_total = 0;
$worked_check = 0;
$shared_total = 0;
$shared_check = 0;
$changed_total = 0;
$changed_check = 0;
$changed_list = [];
$counted_calls = 0;
$global_total = 0;
$global_check = 0;
$north_total = 0;
$south_total = 0;
$side_check = 0;
$closure_total = 0;
$closure_check = 0;
$add_chosen = function (int $given_number) use ($chosen_step): int {
    return $given_number + $chosen_step;
};
$scale_chosen = fn(int $given_number): int => $given_number * $chosen_step;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // A default value, used and not.
    $first_number = rand(1, 1000);
    $second_number = rand(1, 9);
    $default_total += add_step($first_number) + add_step($first_number, $second_number);
    $default_check += 2 * $first_number + $second_number + 3;

    // Arguments given by name: out of order, and with one left out.
    $named_number = rand(1, 1000);
    $named_step = rand(1, 9);
    $named_total += add_step(step_number: $named_step, some_number: $named_number);
    $named_label = join_label($named_number, label_end: '?');
    $named_total += $named_label === 'n' . $named_number . '?';
    $named_check += $named_number + $named_step + 1;

    // A function declared inside an if.
    $given_number = rand(-1000, 1000);
    $scale_factor = rand(1, 9);
    $scaled_total += scale_number($given_number, $scale_factor);
    $scaled_check += $given_number * $scale_factor;

    // Functions with a body in each branch, of which the run picked one.
    $chosen_total += step_number($given_number);
    $chosen_check += $given_number + $chosen_step + 1;
    if (join_step($given_number) === $chosen_word . $given_number) { $chosen_total++; }

    // Through $name(), which holds the function itself or its name, and
    // call_user_func, func_num_args with default values, and one of nphp's
    // own functions.
    $found_name = rand(0, 1) ? count_values(...) : 'COUNT_VALUES';
    $found_number = rand(1, 1000);
    $found_total += $found_name(second_value: $found_number);
    $found_total += call_user_func('add_step', step_number: 1, some_number: $found_number);
    $found_total += count(value: [$found_number, 2]);
    $found_check += 2 * $found_number + 9;

    // Default values worked out at the call: a constant, and an array
    // the function changes.
    $worked_number = rand(1, 1000);
    $worked_total += grow_sum($worked_number) + grow_sum($worked_number, 5);
    $worked_check += 2 * $worked_number + 5 + 2 * BASE_NUMBER + 8;

    // By reference: a total a function adds into, and each element of a
    // list.
    $shared_number = rand(1, 1000);
    add_into($shared_total, $shared_number);
    $shared_check += $shared_number;
    $changed_list[] = $shared_number;
    if ($turn_index % 100 == 99) {
        foreach ($changed_list as &$changed_value) {
            $changed_value += $scale_factor;
        }
        unset($changed_value);
        $changed_total += $changed_list[0] + $changed_list[99];
        $changed_check += $changed_list[0] + $shared_number + $scale_factor;
        $changed_list = [];
    }

    // A counter the function keeps, and a total of the script's own.
    $counted_calls = count_calls();
    add_global($shared_number);
    $global_check += $shared_number;

    // Two of the script's totals by names worked out here.
    $side_name = rand(0, 1) ? 'north_total' : 'south_total';
    add_named($side_name, $shared_number);
    add_into($$side_name, $added_number = rand(1, 9));
    $side_check += $shared_number + $added_number;

    // A closure and an arrow function, with a variable from outside.
    $closure_total += $add_chosen($shared_number) + $scale_chosen($given_number);
    $closure_check += $shared_number + $chosen_step + $given_number * $chosen_step;
}

function add_step(int $some_number, int $step_number = 3): int {
    return $some_number + $step_number;
}
function join_label(int $label_number, string $label_start = 'n', string $label_end = '!'): string {
    return $label_start . $label_number . $label_end;
}
function count_values($first_value = 1, $second_value = 2, $third_value = 3) {
    return func_num_args() + $first_value + $second_value + $third_value;
}
function grow_sum($some_number, $base_number = BASE_NUMBER * 2, $number_pair = [1, 2]) {
    $number_pair[] = $some_number;
    return $some_number + $base_number + $number_pair[0] + count($number_pair);
}
function add_into(&$some_total, $added_number) {
    $some_total += $added_number;
}
function count_calls() {
    static $call_count = 0;
    return ++$call_count;
}
function add_global($added_number) {
    global $global_total;
    $global_total += $added_number;
}
function add_named($total_name, $added_number) {
    global $$total_name;
    $$total_name += $added_number;
}
echo "\ntotals\n";
echo $default_total, ' ', $default_check, "\n";
echo $named_total, ' ', $named_check, "\n";
echo $scaled_total, ' ', $scaled_check, "\n";
echo $chosen_total, ' ', $chosen_check, "\n";
echo $found_total, ' ', $found_check, "\n";
echo $worked_total, ' ', $worked_check, "\n";
echo $shared_total, ' ', $shared_check, "\n";
echo $changed_total, ' ', $changed_check, "\n";
echo $counted_calls, ' ', $turn_index, "\n";
echo $global_total, ' ', $global_check, "\n";
echo $north_total + $south_total, ' ', $side_check, "\n";
echo $closure_total, ' ', $closure_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
