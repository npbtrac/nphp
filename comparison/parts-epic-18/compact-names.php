<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// compact, with names written in the script and names in an array. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
function pack_values($first_number, $second_number)
{
    $label_text = 'n' . $first_number;
    $name_list = ['second_number', 'label_text'];
    return compact('first_number', $name_list);
}
$pack_total = 0;
$pack_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $left_number = rand(1, 1000);
    $right_number = rand(1, 1000);
    $packed_items = pack_values($left_number, $right_number);
    $pack_total += $packed_items['first_number'] + $packed_items['second_number'] + count($packed_items);
    $pack_total += $packed_items['label_text'] === 'n' . $left_number;
    $pack_check += $left_number + $right_number + 4;
}
echo $pack_total, ' ', $pack_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
