<?php
// A value that only the next instruction reads: compiled code keeps it
// in the registers, and stores it only when that instruction can't take
// it as a whole number. Every site here sees whole numbers, then floats,
// strings, booleans, null and arrays, so both ways run.
function show_error($error_level, $error_text)
{
    echo "[", $error_level, " ", $error_text, "]\n";
    return true;
}
set_error_handler('show_error');

// A value, and whether it is a whole number.
function show_value($shown_value)
{
    echo $shown_value, $shown_value === (int) $shown_value ? 'w ' : 'o ';
}

function sum_values($value_items, $other_number)
{
    $value_total = $value_items[0] + $other_number;
    $value_total += $value_items[1] - $other_number;
    $value_total += $other_number - $value_items[1];
    $value_total += 2 * $other_number + $value_items[0] - 3;
    $value_total += count($value_items) + $other_number;
    return $value_total + $value_items['deep']['number'] + 1;
}

$mixed_items = [
    [3, 4, 'deep' => ['number' => 5]],
    [1.5, 4, 'deep' => ['number' => 2.25]],
    ['12', '3.5', 'deep' => ['number' => '7']],
    [true, false, 'deep' => ['number' => null]],
    [null, 9223372036854775807, 'deep' => ['number' => 9223372036854775807]],
    [9223372036854775807, -9223372036854775807, 'deep' => ['number' => 1]],
    ['5 apples', 2, 'deep' => ['number' => 3]],
    [7, 8, 'deep' => ['number' => 9]],
];
$check_total = 0;
for ($turn_index = 0; $turn_index < 24; $turn_index++) {
    $value_items = $mixed_items[$turn_index % 8];
    $other_number = $turn_index % 5;

    // An element, then `+` and `-` on either side.
    $first_sum = $value_items[0] + $other_number;
    $second_sum = $other_number - $value_items[1];
    $third_sum = $value_items[1] - $other_number + $value_items[0] + 1;
    echo $turn_index, ': ';
    show_value($first_sum);
    show_value($second_sum);
    show_value($third_sum);
    echo "\n";

    // A product, a count and a path's element, each taken by a sum.
    $fourth_sum = 2 * $other_number + $value_items[0];
    $fifth_sum = count($value_items) + $other_number - count($mixed_items);
    $sixth_sum = $value_items['deep']['number'] + $other_number - 2;
    show_value($fourth_sum);
    show_value($fifth_sum);
    show_value($sixth_sum);
    echo "\n";

    // Past 64 bits, in the first step and in the one that takes it.
    $big_number = 9223372036854775800 + $other_number;
    $seventh_sum = $big_number + $value_items[1] + 1;
    $eighth_sum = $other_number * 4611686018427387904 + $big_number;
    show_value($seventh_sum);
    show_value($eighth_sum);
    echo "\n";

    // `true` and `false` as numbers.
    $ninth_sum = 1 + ($other_number > 2) + $other_number;
    $ninth_sum += isset($value_items[2]);
    $ninth_sum += ($other_number > 1) - $value_items[1];
    show_value($ninth_sum);
    show_value(($other_number > 3) + $big_number + 7);
    echo "\n";

    // A missing element is null, with its warning first.
    $tenth_sum = $value_items[$other_number] + 1;
    show_value($tenth_sum);
    echo "\n";

    // Elements as the parts of a string.
    $joined_text = "[$value_items[0]] {$value_items[1]}: {$value_items['deep']['number']}";
    echo $joined_text, ' ', sum_values($value_items, $other_number), "\n";
    $check_total += $other_number;
}

// An array as an element read for a sum or a string's part.
$nested_items = [[1, 2], 'text', 5];
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $joined_text = "<$nested_items[$turn_index]> <{$nested_items[2]}>";
    echo $joined_text, "\n";
    $part_count = count($nested_items) + $turn_index;
    echo $part_count, "\n";
}
echo $check_total, "\n";
