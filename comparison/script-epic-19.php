<?php
// What epic 19 has built, in a loop of 1,000,000 turns: a function with a
// default value, called with and without it, arguments given by name, and
// a function declared inside an if, and functions with a body in each
// branch, all with types of parameters and of the returned value. Default values that make an array, and names given to a function
// found by its name, are only in parts-epic-19/ until they meet the limits.
// Every value comes from rand(), so no turn can use what another worked
// out. Totals that must be the same are counted in two ways and printed in
// pairs.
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
}

function add_step(int $some_number, int $step_number = 3): int {
    return $some_number + $step_number;
}
function join_label(int $label_number, string $label_start = 'n', string $label_end = '!'): string {
    return $label_start . $label_number . $label_end;
}
echo "\ntotals\n";
echo $default_total, ' ', $default_check, "\n";
echo $named_total, ' ', $named_check, "\n";
echo $scaled_total, ' ', $scaled_check, "\n";
echo $chosen_total, ' ', $chosen_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
