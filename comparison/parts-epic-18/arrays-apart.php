<?php
// One part of script-epic-18.php alone, in 1,000,000 turns. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$pair_total = 0;
$pair_check = 0;
$swap_total = 0;
$swap_check = 0;
$row_total = 0;
$row_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    // Two values a function returns, by their places and by their keys.
    $given_number = rand(100, 9999);
    [$tens_number, $ones_number] = split_number($given_number);
    $pair_total += $tens_number * 10 + $ones_number;
    ['low' => $low_number, 'high' => $high_number] = find_range($given_number);
    $pair_total += $high_number - $low_number;
    $pair_check += $given_number + 2;

    // Two variables swapped.
    $first_number = $given_number;
    $second_number = rand(1, 99);
    $swap_check += 2 * $first_number + $second_number;
    [$first_number, $second_number] = [$second_number, $first_number];
    $swap_total += $first_number + 2 * $second_number;

    // One in another, of an array that is there.
    $point_row = [$given_number, [$first_number, 'name']];
    [, [$left_number, $point_name]] = $point_row;
    $row_total += $left_number + ($point_name === 'name');
    $row_check += $first_number + 1;
}

function split_number($whole_number)
{
    $ones_number = $whole_number % 10;
    return [($whole_number - $ones_number) / 10, $ones_number];
}

function find_range($middle_number)
{
    return ['low' => $middle_number - 1, 'high' => $middle_number + 1];
}
echo $pair_total, ' ', $pair_check, "\n";
echo $swap_total, ' ', $swap_check, "\n";
echo $row_total, ' ', $row_check, "\n";
