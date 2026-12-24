<?php
// Elements read by a whole number written in the script and written by
// a variable's key or by such a number, in a loop: of lists, of arrays
// with other keys, of strings, and of what is no array at all, with
// PHP's own answers and messages for each.
$pair_list = [3, 'text', 2.5, [7], null, true];
$mixed_map = ['name' => 'n', 7 => 70, 0 => 'zero', -2 => 5, 300 => 9];
$read_total = 0;
$read_text = '';
for ($turn_index = 0; $turn_index < 6; $turn_index++) {
    // A whole number, a string, a float, an array, null, true.
    $read_total += $pair_list[0] + $mixed_map[7] + $mixed_map[-2] + $mixed_map[300];
    $read_text .= $pair_list[1] . $pair_list[2] . ($pair_list[4] ?? 'null') . $pair_list[5] . $mixed_map[0];
    $read_total += count($pair_list[3]) + $pair_list[3][0];
    // Written by a variable's key: whole numbers, strings, digits.
    $number_key = $turn_index * 2;
    $text_key = 'k' . $turn_index;
    $digit_key = '' . ($turn_index + 20);
    $mixed_map[$number_key] = $turn_index;
    $mixed_map[$text_key] = $text_key . '!';
    $mixed_map[$digit_key] = 'digits';
    // Written by a number in the script: over a value, and a new key.
    $mixed_map[7] = $mixed_map[7] + 1;
    $mixed_map[300] = $turn_index;
    $mixed_map[41] = 'new ' . $turn_index;
    $pair_list[0] = $pair_list[0] + $turn_index;
    $pair_list[6] = $turn_index;
    $read_total += $mixed_map[$number_key] + $pair_list[6] + ($mixed_map[$turn_index + 20] === 'digits');
    $read_text .= $mixed_map[$text_key] . $mixed_map[41] . ' ';
}
echo $read_total, ' ', $read_text, "\n";
echo count($mixed_map), ' ', count($pair_list), ' ', $mixed_map[7], ' ', $mixed_map[10], ' ', $mixed_map['k5'], ' ', $mixed_map[25], "\n";
// A copy stays as it was when the other is written.
$copied_map = $mixed_map;
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $copied_map[$turn_index] = 'copied';
    $copied_map[7] = -1;
}
echo $mixed_map[0], ' ', $mixed_map[2], ' ', $mixed_map[7], ' | ', $copied_map[0], ' ', $copied_map[2], ' ', $copied_map[7], "\n";
// A string: its characters, read and written by the same steps.
$word_text = 'abcdef';
$word_total = '';
for ($turn_index = 0; $turn_index < 3; $turn_index++) {
    $word_total .= $word_text[0] . $word_text[5];
    $word_text[$turn_index] = 'x';
    $word_text[5] = 'y';
}
echo $word_total, ' ', $word_text, "\n";
// What is not there, and what is no array.
$empty_list = [];
$whole_number = 5;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    echo $pair_list[9] ?? 'none', ' ', isset($mixed_map[8]) ? 'set' : 'unset', ' ';
    echo $empty_list[0] ?? 'empty', ' ', $whole_number[0] ?? 'number', ' ';
    $empty_list[$turn_index] = $turn_index;
    $new_list[$turn_index] = 'made';
    echo $pair_list[9], $whole_number[0], "|\n";
}
echo count($empty_list), ' ', count($new_list), ' ', $new_list[1], "\n";
// Keys PHP turns into others: true, null, a float.
$turned_map = [];
$true_key = true;
$null_key = null;
for ($turn_index = 0; $turn_index < 2; $turn_index++) {
    $turned_map[$true_key] = 'true ' . $turn_index;
    $turned_map[$null_key] = 'null ' . $turn_index;
}
echo count($turned_map), ' ', $turned_map[1], ' ', $turned_map[''], "\n";
