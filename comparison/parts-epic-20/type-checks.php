<?php
// Part of epic 20 (story 1): what a value is. Each turn takes a value of
// a type rand() picks; the totals are counted in two ways and must agree.
$value_list = [rand(1, 9), rand(1, 9) + 0.5, 'label' . rand(1, 9), rand(0, 1) === 1, null, [rand(1, 9)], '4' . rand(0, 9)];
$found_total = 0;
$found_check = 0;
$numeric_total = 0;
$numeric_check = 0;
$scalar_total = 0;
$scalar_check = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $type_place = rand(0, 6);
    $checked_value = $value_list[$type_place];
    if (is_int($checked_value)) {
        $found_total += 1;
    } elseif (is_float($checked_value)) {
        $found_total += 2;
    } elseif (is_string($checked_value)) {
        $found_total += $type_place + 1;
    } elseif (is_bool($checked_value)) {
        $found_total += 4;
    } elseif (is_null($checked_value)) {
        $found_total += 5;
    } elseif (is_array($checked_value)) {
        $found_total += 6;
    }
    $found_check += $type_place + 1;
    if (is_numeric($checked_value)) { $numeric_total++; }
    if ($type_place < 2 || $type_place === 6) { $numeric_check++; }
    $scalar_total += is_scalar($checked_value) ? 1 : 0;
    $scalar_total += is_countable($checked_value) ? 1 : 0;
    $scalar_check += $type_place === 4 ? 0 : 1;
}
echo $found_total, ' ', $found_check, "\n";
echo $numeric_total, ' ', $numeric_check, "\n";
echo $scalar_total, ' ', $scalar_check, "\n";
