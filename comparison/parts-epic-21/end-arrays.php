<?php
// end-values.php with its arrays given to a function of the script,
// so each of them is really made. In a loop of 1,000,000 turns:
// The first and last keys and values of an array, and whether it is a list.
// The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$value_total = 0;
$value_check = 0;
$turn_count = 0;
$kept_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $first_number = rand(1, 1000);
    $last_number = rand(1, 1000);
    $number_pair = [$first_number, 0, $last_number];
    $value_total += array_first($number_pair) + array_last($number_pair);
    $value_total += array_key_first($number_pair) + array_key_last($number_pair);
    $value_total += array_is_list($number_pair) ? 1 : 0;
    $number_items = [$first_number => 1, 'last' => $last_number];
    $value_total += array_key_first($number_items) + array_last($number_items);
    $value_total += array_is_list($number_items) ? 1 : 0;
    $value_check += 2 * ($first_number + $last_number) + 3;
    $kept_count += keep_arrays($number_pair, $number_items);
}
echo $value_total, ' ', $value_check, "\n";
echo $kept_count, ' ';
echo $turn_count, ' ', $turn_index, "\n";

function keep_arrays($given_one, $given_two) {
    return count($given_one) + count($given_two);
}
