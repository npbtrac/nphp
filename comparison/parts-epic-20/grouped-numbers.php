<?php
// Part of epic 20 (story 2): number_format. Each turn writes numbers
// rand() gives; the totals are counted in two ways and must agree.
$group_total = 0;
$group_check = 0;
$length_total = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $whole_number = rand(1000, 9999999);
    // The digits up to the first `,` are the thousands, or the millions.
    $whole_text = number_format($whole_number);
    $group_total += (int) $whole_text;
    $group_check += $whole_number < 1000000 ? intdiv($whole_number, 1000) : intdiv($whole_number, 1000000);
    $price_text = number_format($whole_number / 100, 2, '.', '');
    $group_total += (float) $price_text;
    $group_check += $whole_number / 100;
    if (number_format($whole_number / 8, 1, ',', '.') !== '') { $length_total++; }
}
echo round($group_total, 2), ' ', round($group_check, 2), "\n";
echo $length_total, ' ', $turn_index, "\n";
