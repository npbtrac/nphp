<?php
// Part of epic 20 (story 2): sprintf and vsprintf. Each turn formats
// numbers rand() gives; the totals are counted in two ways and must
// agree.
$format_total = 0;
$format_check = 0;
$same_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $item_number = rand(1, 999);
    $item_name = 'item' . $item_number;
    // With %s and %d alone, and with a width and a precision.
    if (sprintf('%s: %d of %d', $item_name, $item_number, 1000) === "$item_name: $item_number of 1000") { $same_total++; }
    $padded_number = sprintf('%05d', $item_number);
    $format_total += (int) $padded_number;
    $format_check += $item_number;
    $price_text = sprintf('%.2f|%-8s|%x', $item_number / 4, $item_name, $item_number);
    if ($price_text[0] !== '.') { $same_total++; }
    $format_total += (float) $price_text;
    $format_check += $item_number / 4;
}
echo $format_total, ' ', $format_check, "\n";
echo $same_total, ' ', $turn_index * 2, "\n";
