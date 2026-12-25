<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// typed functions in a file with strict_types, by their name and by a
// name in a variable. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
declare(strict_types=1);
$strict_total = 0;
$strict_check = 0;
$strict_count = 0;
$function_name = rand(1, 2) === 1 ? 'add_first' : 'add_second';
$name_step = $function_name === 'add_first' ? 1 : 2;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $given_number = rand(-1000, 1000);
    $strict_total = $strict_total + scale_strict($given_number, 3) + $function_name($given_number);
    $strict_check = $strict_check + $given_number * 4 + $name_step;
    if (halve_strict($given_number) === $given_number * 0.5) { $strict_count++; }
}
echo $strict_total === $strict_check ? 'same' : 'different', ' ', $strict_count, "\n";

function scale_strict(int $given_number, int $scale_factor): int {
    return $given_number * $scale_factor;
}
function halve_strict(float $given_number): float {
    return $given_number / 2;
}
function add_first(int $given_number): int {
    return $given_number + 1;
}
function add_second(int $given_number): int {
    return $given_number + 2;
}
