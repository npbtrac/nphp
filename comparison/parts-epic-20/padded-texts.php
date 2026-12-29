<?php
// Part of epic 20 (story 4): strings filled up, repeated, wrapped and
// turned round. Each turn changes strings made of numbers rand() gives;
// the totals are counted in two ways and must agree.
$number_total = 0;
$number_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 300000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(10, 99);
    $number_total += (int) str_pad("$second_number", 6, '0', STR_PAD_LEFT);
    $number_check += $second_number;
    if (str_pad("$first_number", 6) === "$first_number   ") { $same_total++; }
    if (str_repeat("$second_number-", 3) === "$second_number-$second_number-$second_number-") { $same_total++; }
    if (strrev(strrev("item $first_number")) === "item $first_number") { $same_total++; }
    if (str_rot13("uryyb $first_number") === "hello $first_number") { $same_total++; }
    if (wordwrap("order $first_number was sent", 10) === "order $first_number\nwas sent") { $same_total++; }
    if (nl2br("$first_number\n$second_number") === "$first_number<br />\n$second_number") { $same_total++; }
    if (chunk_split("$first_number$second_number", 3, '.') === "$first_number.$second_number.") { $same_total++; }
    if (strlen(str_shuffle("mixed $first_number")) === 9) { $same_total++; }
    $number_total += (int) str_increment("$first_number") + (int) str_decrement("$first_number");
    $number_check += $first_number * 2;
}
echo $number_total, ' ', $number_check, "\n";
echo $same_total, ' ', $turn_index * 8, "\n";
