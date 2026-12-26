<?php
// One part of script-epic-19.php alone, in its loop of 1,000,000 turns:
// a function that adds into a total it gets by reference. The numbers
// are in dev-docs/08-benchmarks.md; comparison/compare_parts.py measures
// them.
$added_total = 0;
$added_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $added_number = rand(1, 1000);
    add_into($added_total, $added_number);
    $added_check += $added_number;
}

function add_into(&$some_total, $added_number) {
    $some_total += $added_number;
}
echo $added_total, ' ', $added_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
