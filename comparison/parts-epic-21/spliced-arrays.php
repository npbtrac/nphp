<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_splice that takes values out of a list, puts others in their
// place, and puts one in the middle. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$number_list = [];
for ($item_index = 0; $item_index < 20; $item_index++) {
    $number_list[] = rand(1, 1000);
}
$splice_total = 0;
$splice_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $place_number = rand(0, 16);
    $new_number = rand(1, 1000);
    $removed_list = array_splice($number_list, $place_number, 3);
    $splice_total += count($removed_list) + count($number_list);
    array_splice($number_list, $place_number, 0, [$new_number, $turn_index, $place_number]);
    $splice_total += $number_list[$place_number + 1] + count($number_list);
    $splice_check += 40 + $turn_index;
    $removed_list = array_splice($number_list, $place_number, 2, [$new_number, $new_number]);
    $splice_total += $removed_list[0] + $removed_list[1] + $number_list[$place_number + 1];
    $splice_check += 2 * $new_number + $turn_index;
}
echo $splice_total, ' ', $splice_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
