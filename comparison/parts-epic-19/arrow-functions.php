<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// arrow functions, which use the variables around them: one made once and
// called in every turn, and one made and called in every turn. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$outside_number = rand(1, 9);
$scaled_total = 0;
$scaled_check = 0;
$made_total = 0;
$made_check = 0;
$turn_count = 0;
$scale_number = fn(int $given_number): int => $given_number * $outside_number;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $given_number = rand(1, 1000);
    $scaled_total += $scale_number($given_number);
    $scaled_check += $given_number * $outside_number;
    $second_number = rand(1, 1000);
    $add_numbers = fn($some_number) => $some_number + $given_number + $turn_index;
    $made_total += $add_numbers($second_number);
    $made_check += $second_number + $given_number + $turn_index;
}
echo $scaled_total, ' ', $scaled_check, "\n";
echo $made_total, ' ', $made_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
