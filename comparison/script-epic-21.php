<?php
// Everything epic 21 built so far, in a loop of 1,000,000 turns: the
// functions that look into an array (story 1), and some of those that
// build one of others or change one (story 2). Every value comes from
// rand(), and each turn gives every list it looks into a new one. Totals
// that must be the same are counted in two ways and printed in pairs.
$total_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $total_list[] = rand(1, 1000);
}
$float_list = [1.5, 2.0, 0.5];
$kept_total = array_sum($total_list);
$number_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$name_list = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $name_list[] = 'name ' . rand(1, 1000);
}
$spaced_items = [];
$even_items = [];
for ($item_index = 0; $item_index < 100; $item_index++) {
    $spaced_items[3 * $item_index] = $item_index;
    $even_items['k' . 2 * $item_index] = null;
}
$name_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_items['k' . $item_index] = rand(1, 1000);
}
$repeated_list = [];
$repeated_names = [];
for ($item_index = 0; $item_index < 50; $item_index++) {
    $repeated_list[] = rand(1, 20);
    $repeated_names[] = 'n' . rand(1, 20);
}
$row_items = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $row_items[] = ['id' => 'r' . $item_index, 'size' => rand(1, 1000), 'name' => 'n' . rand(1, 1000)];
}
$short_list = [];
for ($item_index = 0; $item_index < 10; $item_index++) {
    $short_list[] = rand(1, 1000);
}
$letter_items = ['a' => 1, 'b' => 2, 'c' => 3, 'd' => 4, 'e' => 5];
$number_total = 0;
$number_check = 0;
$search_total = 0;
$search_check = 0;
$name_total = 0;
$name_check = 0;
$lookup_total = 0;
$lookup_check = 0;
$list_total = 0;
$list_check = 0;
$end_total = 0;
$end_check = 0;
$count_total = 0;
$count_check = 0;
$column_total = 0;
$column_check = 0;
$pick_total = 0;
$pick_check = 0;
$range_total = 0;
$range_check = 0;
$build_total = 0;
$build_check = 0;
$change_total = 0;
$change_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;

    // The sum, the product, the least and the greatest value of a list.
    $place_number = rand(0, 99);
    $new_number = rand(1, 1000);
    $kept_total += $new_number - $total_list[$place_number];
    $total_list[$place_number] = $new_number;
    $number_total += array_sum($total_list);
    $number_check += $kept_total;
    $number_total += min($total_list) <= $new_number ? 1 : 0;
    $number_total += max($total_list) >= $new_number ? 1 : 0;
    $float_list[1] = $new_number;
    $number_total += array_product($float_list) + array_sum($float_list);
    $number_check += 1.75 * $new_number + 4;

    // A whole number looked for in a list: there, and not there.
    $place_number = rand(0, 99);
    $wanted_number = rand(1, 1000);
    $number_list[$place_number] = $wanted_number;
    $found_place = array_search($wanted_number, $number_list);
    $search_total += $number_list[$found_place] + in_array($wanted_number, $number_list, true);
    $search_total += in_array($wanted_number + 1000, $number_list) ? 1 : 0;
    $search_check += $wanted_number + 1;

    // A string looked for in a list of strings.
    $place_number = rand(0, 99);
    $wanted_name = 'name ' . rand(1, 1000);
    $name_list[$place_number] = $wanted_name;
    $found_place = array_search($wanted_name, $name_list, true);
    $name_total += ($name_list[$found_place] === $wanted_name) + in_array($wanted_name, $name_list);
    $name_check += 2;

    // Whether an array has a key: a whole number, and a string.
    $key_number = rand(0, 299);
    $lookup_total += array_key_exists($key_number, $spaced_items) ? 1 : 0;
    $lookup_check += $key_number % 3 === 0 ? 1 : 0;
    $even_name = 'k' . $key_number;
    $lookup_total += array_key_exists($even_name, $even_items) ? 1 : 0;
    $lookup_total += key_exists($key_number, $even_items) ? 1 : 0;
    $lookup_check += $key_number % 2 === 0 && $key_number < 200 ? 1 : 0;

    // The keys and the values of a list and of an array with keys.
    $place_number = rand(0, 19);
    $new_number = rand(1, 1000);
    $number_list[$place_number] = $new_number;
    $name_items['k' . $place_number] = $new_number;
    $key_list = array_keys($number_list);
    $key_names = array_keys($name_items);
    $value_list = array_values($name_items);
    $list_total += $key_list[$place_number] + count($key_list) + $value_list[$place_number];
    $list_total += $key_names[$place_number] === 'k' . $place_number ? 1 : 0;
    $list_total += count(array_keys($number_list, $new_number)) > 0 ? 1 : 0;
    $list_check += $place_number + 100 + $new_number + 2;

    // The first and the last key and value, and whether an array is a list.
    $first_number = rand(1, 1000);
    $last_number = rand(1, 1000);
    $number_pair = [$first_number, 0, $last_number];
    $end_total += array_first($number_pair) + array_last($number_pair);
    $end_total += array_key_first($number_pair) + array_key_last($number_pair);
    $end_total += array_is_list($number_pair) ? 1 : 0;
    $end_items = [$first_number => 1, 'last' => $last_number];
    $end_total += array_key_first($end_items) + array_last($end_items);
    $end_total += array_is_list($end_items) ? 1 : 0;
    $end_check += 2 * ($first_number + $last_number) + 3;

    // How often each value is in a list, of whole numbers and of strings.
    $place_number = rand(0, 49);
    $new_number = rand(1, 20);
    $repeated_list[$place_number] = $new_number;
    $repeated_names[$place_number] = 'n' . $new_number;
    $number_counts = array_count_values($repeated_list);
    $name_counts = array_count_values($repeated_names);
    $count_total += ($number_counts[$new_number] > 0) + ($name_counts['n' . $new_number] > 0);
    $count_total += array_sum($number_counts) + array_sum($name_counts);
    $count_check += 102;

    // A column of 20 rows, with and without a key for each value.
    $row_number = rand(0, 19);
    $new_size = rand(1, 1000);
    $row_items[$row_number]['size'] = $new_size;
    $size_list = array_column($row_items, 'size');
    $column_total += $size_list[$row_number] + count($size_list);
    $size_items = array_column($row_items, 'size', 'id');
    $column_total += $size_items['r' . $row_number];
    $column_check += 2 * $new_size + 20;

    // Keys taken at random.
    $picked_key = array_rand($number_list);
    $pick_total += isset($number_list[$picked_key]) ? 1 : 0;
    $picked_name = array_rand($letter_items);
    $pick_total += isset($letter_items[$picked_name]) ? 1 : 0;
    $picked_list = array_rand($number_list, 5);
    $pick_total += count($picked_list) + ($picked_list[0] < $picked_list[4]);
    $pick_check += 8;

    // Ranges of whole numbers, of floats and of letters.
    $first_number = rand(1, 1000);
    $number_range = range($first_number, $first_number + 49);
    $range_total += $number_range[49] + count($number_range);
    $step_range = range($first_number + 40, $first_number, 10);
    $range_total += $step_range[4] + count($step_range);
    $float_range = range($first_number, $first_number + 2, 0.5);
    $range_total += $float_range[1];
    $letter_range = range('a', 'j');
    $range_total += $letter_range[$first_number % 10] === 'abcdefghij'[$first_number % 10] ? 1 : 0;
    $range_check += 3 * $first_number + 49 + 50 + 5 + 0.5 + 1;

    // Two lists joined, a part of a list, and each value of a list once.
    $place_number = rand(0, 9);
    $new_number = rand(1, 1000);
    $short_list[$place_number] = $new_number;
    $merged_list = array_merge($short_list, [$new_number, $turn_index]);
    $build_total += $merged_list[$place_number] + $merged_list[11] + count($merged_list);
    $part_list = array_slice($merged_list, $place_number, 3);
    $build_total += $part_list[0] + count($part_list);
    $unique_list = array_unique($repeated_list);
    $build_total += count($unique_list) === count($number_counts) ? 1 : 0;
    $build_check += 2 * $new_number + $turn_index + 12 + 3 + 1;

    // Values put after the last one of a list, and taken off again.
    $new_count = array_push($short_list, $new_number, $turn_index);
    $change_total += $new_count + array_pop($short_list) + array_pop($short_list);
    $change_check += 12 + $turn_index + $new_number;
}
echo "\ntotals\n";
echo $number_total, ' ', $number_check, "\n";
echo $search_total, ' ', $search_check, "\n";
echo $name_total, ' ', $name_check, "\n";
echo $lookup_total, ' ', $lookup_check, "\n";
echo $list_total, ' ', $list_check, "\n";
echo $end_total, ' ', $end_check, "\n";
echo $count_total, ' ', $count_check, "\n";
echo $column_total, ' ', $column_check, "\n";
echo $pick_total, ' ', $pick_check, "\n";
echo $range_total, ' ', $range_check, "\n";
echo $build_total, ' ', $build_check, "\n";
echo $change_total, ' ', $change_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
