<?php
// One part of script-epic-18.php alone, in its loop of 1,000,000 turns:
// extract, with and without its flags, and get_defined_vars. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
function unpack_values($packed_items)
{
    $first_number = 5;
    $taken_count = extract($packed_items, EXTR_SKIP);
    $taken_count += extract($packed_items, EXTR_PREFIX_ALL, 'new');
    return $first_number + $second_number + $new_first_number + $new_second_number + $taken_count + count(get_defined_vars());
}
$unpack_total = 0;
$unpack_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $left_number = rand(1, 1000);
    $right_number = rand(1, 1000);
    $unpack_total += unpack_values(['first_number' => $left_number, 'second_number' => $right_number]);
    $unpack_check += $left_number + 2 * $right_number + 14;
}
echo $unpack_total, ' ', $unpack_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
