<?php
// Results of operators on numbers, written over a variable that holds a
// string or an array: one written in the script, one something else holds
// too, and one only the variable holds.
$total_number = 0;
for ($turn_index = 0; $turn_index < 9; $turn_index++) {
    $whole_number = 483 + $turn_index;
    $power_number = rand(3, 3);
    $made_text = 'made ' . $turn_index;
    $made_list = [$turn_index, 'item'];

    $result_value = 'written';
    $result_value = $whole_number / 3;
    echo $result_value, ' ';
    $result_value = $made_text;
    $result_value = $whole_number / 7;
    echo $result_value, ' ', $made_text, ' ';
    $result_value = 'only ' . $turn_index;
    $result_value = $whole_number / 3;
    echo $result_value, ' ';
    $result_value = [1, 2];
    $result_value = $whole_number / 3;
    echo $result_value, ' ';
    $result_value = $made_list;
    $result_value = $whole_number / 3;
    echo $result_value, ' ', $made_list[1], ' ';

    $result_value = 'written';
    $result_value = $whole_number % 7;
    echo $result_value, ' ';
    $result_value = $made_text;
    $result_value = $whole_number / 4;
    echo $result_value, ' ';
    $result_value = 'written';
    $result_value = $whole_number / $power_number;
    echo $result_value, ' ';
    $result_value = $made_text;
    $result_value = $whole_number % $power_number;
    echo $result_value, ' ';
    $result_value = 'written';
    $result_value = $whole_number ** $power_number;
    echo $result_value, ' ';
    $result_value = $made_text;
    $result_value = $whole_number << $power_number;
    echo $result_value, ' ';
    $result_value = 'written';
    $result_value = $whole_number <=> $power_number;
    echo $result_value, ' ';
    $result_value = $made_text;
    $result_value = intdiv($whole_number, 3);
    echo $result_value, ' ', $made_text, "\n";
    $total_number += $result_value;
}
echo $total_number, "\n";
