<?php
// Part of epic 20 (story 4): the functions that cut a string at its ends
// or change its letters. Each turn changes a string made of numbers rand()
// gives; the totals are counted in two ways and must agree.
$number_total = 0;
$number_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 500000; $turn_index++) {
    $first_number = rand(100, 999);
    $second_number = rand(10, 99);
    $number_total += (int) trim("  $first_number\n") + (int) ltrim("--$second_number", '-');
    $number_check += $first_number + $second_number;
    if (rtrim("$first_number kg  ") === "$first_number kg") { $same_total++; }
    if (chop("$second_number;;", ';') === "$second_number") { $same_total++; }
    $name_text = "item $first_number of";
    if (strtoupper($name_text) === "ITEM $first_number OF") { $same_total++; }
    if (strtolower("ID$second_number") === "id$second_number") { $same_total++; }
    if (ucfirst($name_text) === "Item $first_number of") { $same_total++; }
    if (lcfirst("Item$second_number") === "item$second_number") { $same_total++; }
    if (ucwords($name_text) === "Item $first_number Of") { $same_total++; }
}
echo $number_total, ' ', $number_check, "\n";
echo $same_total, ' ', $turn_index * 7, "\n";
