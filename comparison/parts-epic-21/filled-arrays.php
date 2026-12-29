<?php
// One part of script-epic-21.php alone, in its loop of 1,000,000 turns:
// array_fill from 0 and from another number, and array_pad on both
// sides. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.

$fill_total = 0;
$fill_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $new_number = rand(1, 1000);
    $place_number = rand(0, 19);
    $filled_list = array_fill(0, 20, $new_number);
    $fill_total += $filled_list[$place_number] + count($filled_list);
    $filled_items = array_fill($place_number, 10, 'n' . $new_number);
    $fill_total += count($filled_items) + ($filled_items[$place_number + 9] === 'n' . $new_number);
    $fill_check += $new_number + 31;
    $short_list = [$new_number, $place_number];
    $padded_list = array_pad($short_list, 10, 0);
    $fill_total += $padded_list[1] + count($padded_list);
    $padded_list = array_pad($short_list, -10, $new_number);
    $fill_total += $padded_list[0] + $padded_list[9];
    $fill_check += 2 * $place_number + 10 + $new_number;
}
echo $fill_total, ' ', $fill_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
