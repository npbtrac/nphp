<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// counts of arrays, arrays as conditions, (array) and an array in a
// constant. The numbers are in dev-docs/08-benchmarks.md;
// comparison/compare_parts.py measures them.
const GIVEN_LISTS = [[], [7], [7, 'eight' => 8]];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $given_number = rand(0, 2);
    $given_list = GIVEN_LISTS[$given_number];
    $label_total += count($given_list) + sizeof(GIVEN_LISTS);
    $label_check += $given_number + 3;
    if ($given_list) { $label_total++; }
    $label_check += $given_number > 0;
    $cast_list = (array) $given_number;
    $label_total += $cast_list[0] + count($cast_list);
    $label_check += $given_number + 1;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
