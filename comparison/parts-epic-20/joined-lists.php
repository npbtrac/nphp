<?php
// Part of epic 20 (story 4): strings made arrays and arrays made strings.
// Each turn joins numbers rand() gives and takes them apart again; the
// totals are counted in two ways and must agree.
$number_total = 0;
$number_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(10, 99);
    $list_text = implode(',', [$first_number, $second_number, 'last']);
    if ($list_text === "$first_number,$second_number,last") { $same_total++; }
    $part_list = explode(',', $list_text);
    $number_total += (int) $part_list[0] + (int) $part_list[1];
    $number_check += $first_number + $second_number;
    if (join('-', $part_list) === "$first_number-$second_number-last") { $same_total++; }
    $digit_list = str_split("$first_number$second_number", 3);
    $number_total += (int) $digit_list[0] + (int) $digit_list[1];
    $number_check += $first_number + $second_number;
    $field_list = str_getcsv("$first_number,\"a, b\",$second_number", ',', '"', '');
    $number_total += (int) $field_list[0] + (int) $field_list[2];
    $number_check += $first_number + $second_number;
}
echo $number_total, ' ', $number_check, "\n";
echo $same_total, ' ', $turn_index * 2, "\n";
