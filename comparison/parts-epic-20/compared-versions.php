<?php
// Part of epic 20 (story 3): version_compare. Each turn compares versions
// made of numbers rand() gives; the totals are counted in two ways and
// must agree.
$order_total = 0;
$order_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $first_number = rand(0, 20);
    $second_number = rand(0, 20);
    $order_total += version_compare("8.$first_number.1", "8.$second_number.1");
    $order_check += $first_number <=> $second_number;
    if (version_compare("8.$first_number.0-dev", "8.$second_number", '>=')) { $order_total++; }
    if ($first_number >= $second_number) { $order_check++; }
}
echo $order_total, ' ', $order_check, "\n";
