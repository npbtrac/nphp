<?php
// Whole-number keys looked up again and again in several tables: each
// table gives its own element, whatever another one was asked before,
// and whatever was taken out or put back since.
$first_table = [];
$second_table = [];
$third_table = ['text' => 0];
for ($key_number = 150; $key_number > 0; $key_number -= 3) {
    $first_table[$key_number] = $key_number;
    $second_table[$key_number] = -$key_number;
    $third_table[$key_number * 2] = 'v' . $key_number;
}
$number_total = 0;
$text_total = '';
for ($turn_index = 0; $turn_index < 400; $turn_index++) {
    $key_number = 3 * ($turn_index * 7 % 50) + 3;
    $number_total += $first_table[$key_number] + $second_table[$key_number] * 2;
    $number_total += $first_table[$key_number];
    $text_total .= isset($third_table[$key_number]) ? $third_table[$key_number] : '.';
    $number_total += isset($first_table[$key_number + 1]) ? 1000 : 0;
    $number_total += $second_table[$key_number] ?? 5;
    $number_total += $second_table[$key_number - 1] ?? 5;
    if ($turn_index % 9 == 0) {
        // Taken out and put back: at another place of the table.
        unset($first_table[$key_number]);
        $number_total += isset($first_table[$key_number]) ? 1000 : 1;
        $first_table[$key_number] = $key_number + 1;
        $number_total += $first_table[$key_number];
    }
    if ($turn_index % 11 == 0) {
        // A copy that is written to is another table; the old one stays.
        $copied_table = $second_table;
        $copied_table[$key_number] = 7;
        unset($copied_table[$key_number - 3]);
        $number_total += $copied_table[$key_number] + $second_table[$key_number];
        $number_total += isset($copied_table[$key_number - 3]) ? 1000 : 0;
        $number_total += isset($second_table[$key_number - 3]) ? 2 : 0;
    }
    if ($turn_index % 13 == 0) {
        // A string that is a whole number is that key.
        $text_key = '' . $key_number;
        $number_total += $first_table[$text_key];
        $first_table[$text_key] += 2;
        $first_table['0' . $key_number] = 9;
        $number_total += $first_table[$key_number] + count($first_table);
        unset($first_table['0' . $key_number]);
    }
    // Keys below 0, and one array inside another by the same key.
    $low_table[-$key_number][$key_number] = $turn_index;
    $low_table[$key_number][-$key_number] = $turn_index + 1;
    $number_total += $low_table[-$key_number][$key_number] - $low_table[$key_number][-$key_number];
}
echo $number_total, ' ', count($first_table), ' ', count($second_table), ' ', count($low_table), "\n";
echo $text_total, "\n";
