<?php
// Part of epic 20 (story 3): the functions that search a string. Each
// turn searches a line made of numbers rand() gives; the totals are
// counted in two ways and must agree.
$place_total = 0;
$place_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $item_number = rand(1000, 9999);
    $line_text = "name=Item; number=$item_number; name=Last";
    // Where something is, from the start, from a place and from the end.
    $number_place = strpos($line_text, 'number=');
    $place_total += $number_place + strpos($line_text, 'name', 5) + strrpos($line_text, 'name');
    $place_check += 11 + 24 + 24;
    $place_total += stripos($line_text, 'LAST') + strripos($line_text, 'ITEM');
    $place_check += 29 + 5;
    // Whether it is there.
    if (str_contains($line_text, 'missing')) { $same_total--; }
    if (str_contains($line_text, "$item_number")) { $same_total++; }
    if (str_starts_with($line_text, 'name=') && str_ends_with($line_text, 'Last')) { $same_total++; }
    // How often.
    $place_total += substr_count($line_text, 'name=');
    $place_check += 2;
}
echo $place_total, ' ', $place_check, "\n";
echo $same_total, ' ', $turn_index * 2, "\n";
