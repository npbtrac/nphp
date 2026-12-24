<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns: a
// function with a default value, called with and without it. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$default_total = 0;
$default_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    // A default value, used and not.
    $first_number = rand(1, 1000);
    $second_number = rand(1, 9);
    $default_total += add_step($first_number) + add_step($first_number, $second_number);
    $default_check += 2 * $first_number + $second_number + 3;
}

function add_step($some_number, $step_number = 3) {
    return $some_number + $step_number;
}
echo $default_total, ' ', $default_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
