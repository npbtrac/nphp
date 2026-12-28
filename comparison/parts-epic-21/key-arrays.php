<?php
// key-lists.php with its arrays given to a function of the script,
// so each of them is really made. In a loop of 1,000,000 turns:
// array_keys and array_values of a list and of an array with keys, one value
// of each new in each turn. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$list_total = 0;
$list_check = 0;
$turn_count = 0;
$kept_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $number_list[$place_number] = $new_number;
    $name_items['k' . $place_number] = $new_number;
    $key_list = array_keys($number_list);
    $name_list = array_keys($name_items);
    $value_list = array_values($name_items);
    $list_total += $key_list[$place_number] + count($key_list) + $value_list[$place_number];
    $list_total += $name_list[$place_number] === 'k' . $place_number ? 1 : 0;
    $list_total += count(array_keys($number_list, $new_number)) > 0 ? 1 : 0;
    $list_check += $place_number + 100 + $new_number + 2;
    $kept_count += keep_arrays($key_list, $name_list, $value_list);
}
echo $list_total, ' ', $list_check, "\n";
echo $kept_count, ' ';
echo $turn_count, ' ', $turn_index, "\n";

function keep_arrays($given_one, $given_two, $given_three) {
    return count($given_one) + count($given_two) + count($given_three);
}
