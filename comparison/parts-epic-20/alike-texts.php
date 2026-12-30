<?php
// Part of epic 20 (story 4): how alike strings are, how they sound, and a
// text without its tags. Each turn asks about strings made of numbers
// rand() gives; the totals are counted in two ways and must agree.
$count_total = 0;
$count_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 200000; $turn_index++) {
    $first_number = rand(100, 999);
    $count_total += similar_text("order $first_number", "border $first_number", $alike_percent);
    $count_check += 9;
    if ($alike_percent > 94) { $same_total++; }
    $count_total += levenshtein("item $first_number", "items $first_number!");
    $count_check += 2;
    if (soundex("Robert$first_number") === 'R163') { $same_total++; }
    if (metaphone("Thumb $first_number") === '0M') { $same_total++; }
    if (strip_tags("<p>Order <b>$first_number</b></p>") === "Order $first_number") { $same_total++; }
    if (hebrev("item $first_number") === "item $first_number") { $same_total++; }
}
echo $count_total, ' ', $count_check, "\n";
echo $same_total, ' ', $turn_index * 5, "\n";
