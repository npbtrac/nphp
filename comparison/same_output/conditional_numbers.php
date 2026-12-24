<?php
// Number functions called by functions that are declared only in some runs.
$given_number = rand(5, 5);
if (!function_exists('intdiv')) { function intdiv($first_number, $second_number) { return 'own'; } }
if (!function_exists('half_of')) { function half_of($first_number) { return intdiv($first_number, 2) + abs(-$first_number) + round($first_number / 2); } }
if ($given_number > 4) { function pick_most($first_number, $second_number = 7) { return max($first_number, $second_number) . min($first_number, $second_number); } }
else { function pick_most($first_number, $second_number = 9) { return sqrt($second_number); } }
$item_total = 0;
for ($turn_index = 0; $turn_index < 20; $turn_index++) { $item_total += half_of($turn_index); $item_total += (int) pick_most($turn_index); $item_total += round(half_of(first_number: $turn_index), precision: 0); }
echo $item_total, "\n";
