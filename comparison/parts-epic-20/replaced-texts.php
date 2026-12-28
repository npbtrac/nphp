<?php
// Part of epic 20 (story 4): the functions that replace parts of a string.
// Each turn changes a text with numbers rand() gives; what is the same is
// counted.
$same_total = 0;
$count_total = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(10, 99);
    $note_text = "Dear NAME, your order $first_number has $second_number items, NAME.";
    if (str_replace('NAME', 'Ann', $note_text) === "Dear Ann, your order $first_number has $second_number items, Ann.") { $same_total++; }
    $short_text = "$first_number-$second_number-x";
    if (str_replace(['-', 'x'], ['/', 'y'], $short_text, $replaced_count) === "$first_number/$second_number/y") { $same_total++; }
    $count_total += $replaced_count;
    if (str_ireplace('X', 'z', $short_text) === "$first_number-$second_number-z") { $same_total++; }
    if (strtr($short_text, '-x', '_z') === "{$first_number}_{$second_number}_z") { $same_total++; }
    if (strtr($note_text, ['NAME' => 'Bo', 'order' => 'parcel']) === "Dear Bo, your parcel $first_number has $second_number items, Bo.") { $same_total++; }
}
echo $same_total, ' ', $turn_index * 5, "\n";
echo $count_total, ' ', $turn_index * 3, "\n";
