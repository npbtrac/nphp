<?php
// Part of epic 20 (story 1): values made another type. Every value comes
// from rand(); the totals are counted in two ways and must agree.
$whole_total = 0;
$whole_check = 0;
$float_total = 0;
$float_check = 0;
$text_total = 0;
$text_check = 0;
$truth_total = 0;
$truth_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_number = rand(0, 999999);
    $number_text = strval($turn_number);
    if ($number_text == $turn_number) { $text_total++; }
    $text_check++;
    $whole_total += intval($number_text) + intval($turn_number / 8) * 8 + ($turn_number & 7);
    $whole_check += $turn_number * 2;
    $whole_total += intval($number_text, 16) - intval("0x$number_text", 0) + $turn_number;
    $whole_check += $turn_number;
    $float_total += floatval($turn_number) / 2 + floatval("$turn_number.5");
    $float_check += $turn_number * 1.5 + 0.5;
    $small_number = rand(0, 3);
    $truth_total += boolval($small_number) ? 1 : 0;
    $truth_check += $small_number > 0 ? 1 : 0;
}
echo $whole_total, ' ', $whole_check, "\n";
echo $float_total, ' ', $float_check, "\n";
echo $text_total, ' ', $text_check, "\n";
echo $truth_total, ' ', $truth_check, "\n";
