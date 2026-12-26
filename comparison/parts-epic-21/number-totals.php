<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_sum, array_product, min and max of lists, one value of them new in
// each turn. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$float_list = [1.5, 2.0, 0.5];
$list_total = array_sum($number_list);
$number_total = 0;
$number_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 99);
    $new_number = rand(1, 1000);
    $list_total += $new_number - $number_list[$place_number];
    $number_list[$place_number] = $new_number;
    $number_total += array_sum($number_list);
    $number_check += $list_total;
    $number_total += min($number_list) <= $new_number ? 1 : 0;
    $number_total += max($number_list) >= $new_number ? 1 : 0;
    $float_list[1] = $new_number;
    $number_total += array_product($float_list) + array_sum($float_list);
    $number_check += 1.75 * $new_number + 4;
}
echo $number_total, ' ', $number_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
