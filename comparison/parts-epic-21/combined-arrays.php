<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_combine, array_fill_keys and array_flip of lists of strings and
// of whole numbers. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
$name_list = [];
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $name_list[] = 'n' . 1000 * $item_index;
    $number_list[] = 50 * $item_index;
}
$combine_total = 0;
$combine_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 19);
    $new_number = rand(1, 49);
    $name_list[$place_number] = 'n' . (1000 * $place_number + $new_number);
    $number_list[$place_number] = 50 * $place_number + $new_number;
    $new_name = $name_list[$place_number];
    $combined_items = array_combine($name_list, $number_list);
    $combine_total += $combined_items[$new_name] + count($combined_items);
    $combine_check += $number_list[$place_number] + 20;
    $filled_items = array_fill_keys($name_list, $new_number);
    $combine_total += $filled_items[$new_name] + count($filled_items);
    $combine_check += $new_number + 20;
    $flipped_names = array_flip($name_list);
    $flipped_numbers = array_flip($number_list);
    $combine_total += $flipped_names[$new_name] + $flipped_numbers[$number_list[$place_number]];
    $combine_check += 2 * $place_number;
}
echo $combine_total, ' ', $combine_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
