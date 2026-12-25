<?php
// A large part of epic 18, measured by hand and not in CI: a table of
// 100,000 whole-number keys that are not in order, written and read by
// its key in every turn. More keys than nphp keeps places for. The
// numbers are in dev-docs/08-benchmarks.md; comparison/compare_parts.py
// measures them.
$number_items = [];
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $label_number = rand(0, 99999);
    $number_key = $label_number * 7 + 3;
    $number_items[$number_key] = $label_number;
    $label_total += $number_items[$number_key];
    $label_check += $label_number;
    $other_key = rand(0, 99999) * 7 + 3;
    $number_items[$other_key] ??= 0;
    $number_items[$other_key] += 2;
    $label_total += $number_items[$other_key] > 1;
    $label_check++;
}
echo $label_total, ' ', $label_check, "\n";
echo $turn_count, ' ', $turn_index, "\n";
