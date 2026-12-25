<?php
// A large part of epic 18, measured by hand and not in CI: isset, empty
// and ?? on a table that holds 100,000 keys, where half the keys asked
// for are there and half are not, and a key taken out and written again.
// More keys than nphp keeps places for. The numbers are in
// dev-docs/08-benchmarks.md; comparison/compare_parts.py measures them.
$check_items = [];
for ($fill_index = 0; $fill_index < 100000; $fill_index++) {
    $check_items['name' . $fill_index] = $fill_index + 1;
}
$label_total = 0;
$label_check = 0;
$turn_count = 0;
for ($turn_index = 0; $turn_index < 1000000; $turn_index++) {
    $turn_count++;
    $check_number = rand(0, 199999);
    $check_key = 'name' . $check_number;
    $label_total += isset($check_items[$check_key]) ? 1 : 0;
    $label_total += empty($check_items[$check_key]) ? 0 : 1;
    $label_total += $check_items[$check_key] ?? 0;
    $label_total += isset($check_items[$check_number]) ? 1 : 0;
    $label_check += $check_number < 100000 ? $check_number + 3 : 0;
    $other_number = rand(0, 99999);
    $other_key = 'name' . $other_number;
    unset($check_items[$other_key]);
    $label_total += isset($check_items[$other_key]) ? 1 : 0;
    $check_items[$other_key] = $other_number + 1;
}
echo $label_total, ' ', $label_check, "\n";
echo count($check_items), " 100000\n";
echo $turn_count, ' ', $turn_index, "\n";
